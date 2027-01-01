//! `detect` — the PURE signal-detection core (ADR-015 D2).
//!
//! Sibling of [`derive_candidates`](crate::derive_candidates): where
//! `derive_candidates` maps already-detected [`Signal`](ports::Signal)s onto
//! philosophy candidates, `detect_signals` DECIDES which of the bounded
//! [`SignalKind`](ports::SignalKind)s a REAL public repo exhibits from the
//! structured facts the effect shell reshaped out of GitHub's public answers.
//! PURE: [`RepoFacts`] in, `Vec<Signal>` out; NO I/O.
//!
//! ## A rule fires only when its evidence meets the definition (ADR-015 D2)
//!
//! Three conditions hold over every rule here:
//!
//! 1. **Share** — a language counts only at 50% or more of the code, measured
//!    in bytes, and the signal says how much it measured.
//! 2. **Place** — files under tests, fixtures, examples, samples, benchmarks,
//!    demos, docs, vendored code or dev containers do not count, and a
//!    lockfile counts only at the root.
//! 3. **Silence** — when the evidence is missing or was not read, the rule
//!    says nothing. It never guesses.
//!
//! The philosophies whose I1 rule is silence itself — semantic-versioning,
//! reproducible-builds and test-driven — reach a reader only when their owner
//! declares them as a repo topic. `TestRatioOrCiMatrix` keeps its name and its
//! mapping entry, and no rule emits it: tests in CI show continuous
//! integration, which is I2's signal (ADR-015 D2).

use ports::{Signal, SignalKind};

use crate::repo_facts::RepoFacts;
use crate::repo_path::{directories, extension, file_name, file_stem, is_excluded_place};

/// Statically typed languages for `StaticTypeSafetyLanguage` (ADR-015 D2, I2c).
/// Stored LOWERCASE so the match against forge language names is
/// case-insensitive. C, C++ and Objective-C are deliberately absent: their type
/// systems accept unsafe casts. TypeScript joins the list in I2, where a strict
/// root `tsconfig` can be read.
pub const STATIC_TYPE_SAFE_LANGUAGES: [&str; 12] = [
    "rust", "haskell", "ocaml", "scala", "kotlin", "go", "swift", "elm", "f#", "c#", "java",
    "blood",
];

/// TypeScript, which is statically typed only as far as its compiler is told
/// to be (ADR-015 D2): it counts with a strict root `tsconfig`, and not
/// otherwise. Lowercase, like the rest of the admitted names.
pub const TYPESCRIPT: &str = "typescript";

/// The languages whose share evidences memory-safety (ADR-015 D2, I2c): the
/// seeded definition asks for STATIC safety with no data races, which Rust and
/// Blood give (compile-time ownership checks with no garbage collector). A
/// garbage-collected language is not it (ADR-015 §4) — to include one, the
/// definition changes, not this rule.
pub const MEMORY_SAFE_LANGUAGES: [&str; 2] = ["rust", "blood"];

/// Map a non-excluded file path to a language whose files are not yet counted
/// by GitHub's `/languages` API (ADR-015 D2, I2c). PURE + total.
///
/// **Sunset note:** remove the `.blood` entry once GitHub's `/languages` API
/// (Linguist) reports `Blood` directly.
/// **Multi-forge note:** kept forge-neutral here so future GitLab and Gitea
/// adapters can also supplement or derive `RepoFacts.language_bytes` from tree
/// blob sizes without coupling `scraper-domain` to GitHub.
pub fn uncounted_tree_language(path: &str) -> Option<&'static str> {
    if is_excluded_place(path) {
        return None;
    }
    match extension(path).as_str() {
        "blood" => Some("Blood"),
        _ => None,
    }
}

/// Merge tree-derived language byte counts into a forge's reported
/// `language_bytes` without double-counting any language the forge already
/// reported (ADR-015 D2, I2c). PURE + total.
///
/// Keeps `RepoFacts.language_bytes` forge-neutral for GitHub today and for
/// GitLab / Gitea later. Once GitHub reports `"Blood"` in `/languages`, the
/// tree-derived `"Blood"` entry is ignored automatically.
pub fn supplement_languages(
    mut reported: Vec<(String, u64)>,
    tree_bytes: &[(String, u64)],
) -> Vec<(String, u64)> {
    let mut added = false;
    for (lang, bytes) in tree_bytes {
        if *bytes == 0 {
            continue;
        }
        let already_reported = reported
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(lang));
        if !already_reported {
            reported.push((lang.clone(), *bytes));
            added = true;
        }
    }
    if added {
        reported.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    reported
}

/// Lockfiles that pin a repo's dependencies, counted AT THE ROOT only
/// (ADR-015 D2, Place): a lockfile in a nested example or benchmark pins that
/// example, not the repo. `flake.lock` is deliberately absent — it can cover
/// only the Nix shell.
const ROOT_LOCKFILES: [&str; 16] = [
    "pixi.lock",
    "Cargo.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "uv.lock",
    "poetry.lock",
    "Pipfile.lock",
    "go.sum",
    "Gemfile.lock",
    "composer.lock",
    "mix.lock",
    "pubspec.lock",
    "Package.resolved",
];

/// Folders of documents agreed before the code (ADR-015 D2). `spec/` is
/// deliberately absent: it is a common test folder.
const DESIGN_DOC_FOLDERS: [&str; 5] = ["rfcs", "proposals", "specs", "specifications", "openspec"];

/// Document file extensions a design-doc folder must hold: Markdown,
/// reStructuredText or AsciiDoc (ADR-015 D2). A folder of pictures is not a
/// written contract.
const DOC_EXTENSIONS: [&str; 5] = ["md", "markdown", "rst", "adoc", "asciidoc"];

/// File stems that introduce a design-doc folder and agree nothing themselves
/// (ADR-015 D2): a folder that holds only these is still empty.
const FOLDER_INTRODUCTIONS: [&str; 3] = ["index", "readme", "template"];

/// How many folders deep an OpenAPI file may sit and still be the repo's own
/// contract (ADR-015 D2). Deeper ones describe one module of the repo.
const CONTRACT_MAX_FOLDERS: usize = 2;

/// Detect the bounded public signals a real repo exhibits from its
/// [`RepoFacts`]. PURE + total.
///
/// Each rule is INDEPENDENT and gives AT MOST ONE signal; the returned vector
/// is the union of the rules that fired, in the order ADR-015 D2 names, with
/// the owner's declared topics last. A philosophy appears where its first
/// signal does.
pub fn detect_signals(facts: &RepoFacts) -> Vec<Signal> {
    detect(facts).signals
}

/// What a scan DETECTED: the signals, and whether a limit left some workflow
/// evidence unread (ADR-015 D3, I2c).
///
/// A scan that read less than the rules wanted is `ContentsCutShort`, and a
/// harvest that is not complete withdraws no waiting suggestion (ADR-015 D4);
/// [`detect_signals`] is the thin form for a caller that only reads signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub signals: Vec<Signal>,
    /// A workflow a limit refused, or an expansion a limit did not do.
    pub workflow_evidence_unread: bool,
}

/// [`detect_signals`], also saying whether a limit left evidence unread. PURE.
pub fn detect(facts: &RepoFacts) -> Detection {
    // Parsed ONCE for the whole scan and read by each content rule.
    let workflows = crate::content_rules::ReadWorkflows::of(facts);
    let mut signals: Vec<Signal> = [
        detect_memory_safety_language(facts),
        detect_dependency_manifest_pinned(facts),
        crate::content_rules::detect_semantic_versioning(facts, &workflows),
        detect_design_documents(facts),
        crate::content_rules::detect_continuous_integration(facts, &workflows),
        detect_static_type_safety_language(facts),
        detect_infrastructure_as_code(facts),
        crate::content_rules::detect_reproducible_builds(facts, &workflows),
        crate::content_rules::detect_security_supply_chain(facts, &workflows),
        detect_contract_first_schema(facts),
        detect_bdd_feature_specs(facts),
    ]
    .into_iter()
    .flatten()
    .collect();
    signals.extend(detect_declared_philosophy_topics(facts));
    Detection {
        signals,
        workflow_evidence_unread: workflows.evidence_unread(),
    }
}

pub(crate) fn repo_blob_url(facts: &RepoFacts, path: &str) -> String {
    let branch = facts.default_branch.as_deref().unwrap_or("HEAD");
    format!(
        "{}/blob/{branch}/{path}",
        facts.source_url.trim_end_matches('/')
    )
}

/// The first path the predicate admits, in GitHub's own order.
fn find_tree_path(facts: &RepoFacts, predicate: impl Fn(&str) -> bool) -> Option<&str> {
    facts
        .tree_paths
        .iter()
        .map(String::as_str)
        .find(|p| predicate(p))
}

/// A path that counts: it is listed, and it is not in an excluded place.
fn find_counting_path(facts: &RepoFacts, predicate: impl Fn(&str) -> bool) -> Option<&str> {
    find_tree_path(facts, |path| !is_excluded_place(path) && predicate(path))
}

// -----------------------------------------------------------------------------
// Share — a language counts only at 50% or more of the code (ADR-015 D2)
// -----------------------------------------------------------------------------

/// What a share rule measured: the languages it counted, in GitHub's order,
/// and their WHOLE percentage of the code, rounded down.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LanguageShare {
    counted: Vec<String>,
    percent: u64,
}

impl LanguageShare {
    /// The evidence text a reader can check: "Rust is 95% of the code",
    /// "Go and Java are 84% of the code" (ADR-015 D2, a share names what was
    /// measured).
    fn evidence(&self) -> String {
        let verb = if self.counted.len() == 1 { "is" } else { "are" };
        format!("{} {verb} {}% of the code", self.named(), self.percent)
    }

    /// The counted languages as a reader reads a list of them.
    fn named(&self) -> String {
        match self.counted.split_last() {
            None => String::new(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        }
    }
}

/// The share `admitted` languages hold of a repo's code, when it reaches half
/// of it (ADR-015 D2, Share). PURE + total.
///
/// The half is decided on the BYTES (`2 * part >= total`), never on the
/// rounded percentage, so a repo one byte short of half does not pass as
/// half. `None` when nothing was counted (silence), or when the admitted
/// languages hold less than half.
fn language_share(facts: &RepoFacts, admitted: &[&str]) -> Option<LanguageShare> {
    let total: u64 = facts.language_bytes.iter().map(|(_, bytes)| bytes).sum();
    if total == 0 {
        return None;
    }
    let counted: Vec<(String, u64)> = facts
        .language_bytes
        .iter()
        .filter(|(name, bytes)| *bytes > 0 && admitted.contains(&name.to_lowercase().as_str()))
        .cloned()
        .collect();
    let part: u64 = counted.iter().map(|(_, bytes)| bytes).sum();
    if 2 * part < total {
        return None;
    }
    Some(LanguageShare {
        counted: counted.into_iter().map(|(name, _)| name).collect(),
        // Whole percentage, rounded down: integer arithmetic, so the number a
        // reader sees is the number that was measured.
        percent: part * 100 / total,
    })
}

/// memory-safety (ADR-015 D2): Rust is 50% or more of the code. The signal
/// names the share it measured — never "no unsafe blocks", which nothing here
/// read.
fn detect_memory_safety_language(facts: &RepoFacts) -> Option<Signal> {
    let share = language_share(facts, &MEMORY_SAFE_LANGUAGES)?;
    Some(Signal {
        kind: SignalKind::MemorySafetyLanguage,
        value: share.evidence(),
        source_url: facts.source_url.clone(),
    })
}

/// type-safety (ADR-015 D2): statically typed languages are 50% or more of
/// the code, together. TypeScript counts only where the ROOT `tsconfig` was
/// read and turns the compiler's strict checks on — its own, or a base of this
/// repo that it extends and this scan read (I2, I2b) — and then the inference
/// links the file that SETS `strict`, because it is the file that decided the
/// rule (ADR-015 D2, evidence links for content rules).
fn detect_static_type_safety_language(facts: &RepoFacts) -> Option<Signal> {
    let strict_typescript = crate::content_rules::strict_typescript_config(facts);
    let mut admitted = STATIC_TYPE_SAFE_LANGUAGES.to_vec();
    if strict_typescript.is_some() {
        admitted.push(TYPESCRIPT);
    }
    let share = language_share(facts, &admitted)?;
    let counted_typescript = share
        .counted
        .iter()
        .any(|language| language.eq_ignore_ascii_case(TYPESCRIPT));
    let source_url = match strict_typescript.filter(|_| counted_typescript) {
        Some(tsconfig) => repo_blob_url(facts, &tsconfig),
        None => facts.source_url.clone(),
    };
    Some(Signal {
        kind: SignalKind::StaticTypeSafetyLanguage,
        value: share.evidence(),
        source_url,
    })
}

// -----------------------------------------------------------------------------
// Place — what a file proves depends on where it is (ADR-015 D2)
// -----------------------------------------------------------------------------

/// dependency-pinning (ADR-015 D2): a lockfile is AT THE ROOT. A lockfile in
/// an example or a benchmark pins that, not the repo, and `flake.lock` can
/// cover only the Nix shell.
fn detect_dependency_manifest_pinned(facts: &RepoFacts) -> Option<Signal> {
    if let Some(path) = find_tree_path(facts, |path| {
        !path.contains('/') && ROOT_LOCKFILES.contains(&path)
    }) {
        return Some(Signal {
            kind: SignalKind::DependencyManifestPinned,
            value: format!("{path} committed (pinned dependencies)"),
            source_url: repo_blob_url(facts, path),
        });
    }
    // GitHub listed no files: the single-file probe of the ROOT Cargo.lock is
    // what was read instead, and a 200 is the same root lockfile.
    let cargo_lock_url = facts.cargo_lock_url.as_deref()?;
    Some(Signal {
        kind: SignalKind::DependencyManifestPinned,
        value: "Cargo.lock committed (pinned dependencies)".to_string(),
        source_url: cargo_lock_url.to_string(),
    })
}

/// Whether `path` is a document inside a design-doc folder at the root or in
/// `docs/` (ADR-015 D2). A folder deeper than that does not count, and the
/// folder must hold a DOCUMENT: a folder of pictures, or of an index page
/// alone, is no written contract.
fn is_design_document(path: &str) -> bool {
    let folders = directories(path);
    let names_a_design_folder =
        |segment: &&str| DESIGN_DOC_FOLDERS.contains(&segment.to_lowercase().as_str());
    let placed = match folders.as_slice() {
        [first, ..] if names_a_design_folder(first) => true,
        [first, second, ..] if first.eq_ignore_ascii_case("docs") => names_a_design_folder(second),
        _ => false,
    };
    placed
        && DOC_EXTENSIONS.contains(&extension(path).as_str())
        && !FOLDER_INTRODUCTIONS.contains(&file_stem(path).to_lowercase().as_str())
}

/// documentation-first (ADR-015 D2): a folder of documents agreed before the
/// code — `rfcs/`, `proposals/`, `specs/`, `specifications/` or `openspec/`,
/// at the root or in `docs/`. A README's size and a `docs/` folder show that
/// documentation exists, not that it came first, so neither fires this.
fn detect_design_documents(facts: &RepoFacts) -> Option<Signal> {
    let path = find_tree_path(facts, is_design_document)?;
    Some(Signal {
        kind: SignalKind::DocsPresentAndSubstantial,
        value: format!("proposal or specification document ({path})"),
        source_url: repo_blob_url(facts, path),
    })
}

/// Whether `path` provisions infrastructure: Terraform, Bicep, Pulumi,
/// Kustomize or Helm (ADR-015 D2). A Dockerfile, a dev container and an
/// example provision nothing.
fn provisions_infrastructure(path: &str) -> bool {
    let name = file_name(path);
    let extension = extension(path);
    extension == "tf"
        || extension == "bicep"
        || name.eq_ignore_ascii_case("kustomization.yaml")
        || name.eq_ignore_ascii_case("kustomization.yml")
        || name.eq_ignore_ascii_case("Chart.yaml")
        || (name.to_lowercase().starts_with("pulumi.")
            && (extension == "yaml" || extension == "yml"))
}

/// infrastructure-as-code (ADR-015 D2): a provisioning manifest outside the
/// excluded places.
fn detect_infrastructure_as_code(facts: &RepoFacts) -> Option<Signal> {
    let path = find_counting_path(facts, provisions_infrastructure)?;
    Some(Signal {
        kind: SignalKind::InfrastructureAsCodeManifest,
        value: format!("infrastructure-as-code manifest ({path})"),
        source_url: repo_blob_url(facts, path),
    })
}

/// Whether `path` is a published API contract: an OpenAPI document near the
/// top of the repo, or an ATProto lexicon (ADR-015 D2).
fn is_published_contract(path: &str) -> bool {
    let stem = file_stem(path);
    let extension = extension(path);
    let document = matches!(extension.as_str(), "yaml" | "yml" | "json");
    let names_openapi = document && (stem == "openapi" || stem == "swagger");
    (names_openapi && directories(path).len() <= CONTRACT_MAX_FOLDERS)
        || (path.starts_with("lexicons/") && extension == "json")
}

/// Whether a `.proto` file is a published contract rather than an internal
/// message: `buf.yaml` at the root declares the module, or the file sits in a
/// root `proto/` or `api/` folder (ADR-015 D2).
fn is_declared_proto(facts: &RepoFacts, path: &str) -> bool {
    if extension(path) != "proto" {
        return false;
    }
    let buf_module = facts
        .tree_paths
        .iter()
        .any(|p| p == "buf.yaml" || p == "buf.yml");
    buf_module || path.starts_with("proto/") || path.starts_with("api/")
}

/// api-first (ADR-015 D2): an OpenAPI file, a lexicon, or `.proto` files the
/// repo publishes as its contract. `.proto` files in tests or inside a
/// transport are messages between its own parts, not an offered API.
fn detect_contract_first_schema(facts: &RepoFacts) -> Option<Signal> {
    let path = find_counting_path(facts, |path| {
        is_published_contract(path) || is_declared_proto(facts, path)
    })?;
    Some(Signal {
        kind: SignalKind::ContractFirstSchema,
        value: format!("published API contract ({path})"),
        source_url: repo_blob_url(facts, path),
    })
}

/// Whether `path` defines the steps a feature file's sentences run (ADR-015
/// D2): a file in a `steps` or `step_definitions` folder, or one whose stem
/// ends in `step` or `steps`.
fn defines_steps(path: &str) -> bool {
    let in_steps_folder = directories(path).iter().any(|segment| {
        let segment = segment.to_lowercase();
        segment == "steps" || segment == "step_definitions" || segment == "step-definitions"
    });
    let stem = file_stem(path);
    in_steps_folder || stem.ends_with("step") || stem.ends_with("steps")
}

/// behavior-driven-development (ADR-015 D2): `.feature` files outside the
/// excluded places, AND step definitions. A feature file nobody runs is a
/// document, not a practice.
fn detect_bdd_feature_specs(facts: &RepoFacts) -> Option<Signal> {
    let feature = find_counting_path(facts, |path| extension(path) == "feature")?;
    let steps = find_tree_path(facts, |path| {
        let extension = extension(path);
        extension != "feature"
            && !DOC_EXTENSIONS.contains(&extension.as_str())
            && defines_steps(path)
    })?;
    Some(Signal {
        kind: SignalKind::BddFeatureSpecs,
        value: format!("feature files with step definitions ({feature}, {steps})"),
        source_url: repo_blob_url(facts, feature),
    })
}

/// Any seeded philosophy the owner declared as a repo topic, by name or alias
/// (ADR-015 D2, last row; unchanged). One signal per philosophy, in the order
/// the topics are served.
fn detect_declared_philosophy_topics(facts: &RepoFacts) -> Vec<Signal> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for topic in &facts.topics {
        let Some(seed) = lexicon::philosophy::resolve(topic) else {
            continue;
        };
        if seen.contains(&seed.name) {
            continue;
        }
        seen.push(seed.name.clone());
        out.push(Signal {
            kind: SignalKind::DeclaredPhilosophyTopic,
            value: format!("{}{}", crate::derive::TOPIC_SIGNAL_PREFIX, seed.name),
            source_url: facts.source_url.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A GitHub-shaped public repo URL strategy so a detected signal's
    /// `source_url` is realistic.
    fn arb_source_url() -> impl Strategy<Value = String> {
        "https://github\\.com/[a-z0-9-]{1,16}/[a-z0-9-]{1,16}"
    }

    fn facts_with(language_bytes: &[(&str, u64)], tree_paths: &[&str]) -> RepoFacts {
        RepoFacts {
            source_url: "https://github.com/acme/widget".to_string(),
            default_branch: Some("main".to_string()),
            language_bytes: language_bytes
                .iter()
                .map(|(name, bytes)| ((*name).to_string(), *bytes))
                .collect(),
            tree_paths: tree_paths.iter().map(|p| (*p).to_string()).collect(),
            ..Default::default()
        }
    }

    fn kinds(facts: &RepoFacts) -> Vec<SignalKind> {
        detect_signals(facts).iter().map(|s| s.kind).collect()
    }

    fn value_of(facts: &RepoFacts, kind: SignalKind) -> Option<String> {
        detect_signals(facts)
            .into_iter()
            .find(|s| s.kind == kind)
            .map(|s| s.value)
    }

    /// ADR-015 D2, Share: the half is decided on the bytes, so a repo exactly
    /// half Rust counts and one byte short does not — whatever the rounded
    /// percentage says. The signal names the share it measured.
    #[test]
    fn a_language_counts_at_exactly_half_the_code_and_not_one_byte_below() {
        let half = facts_with(&[("Rust", 50_000), ("C", 50_000)], &[]);
        let short = facts_with(&[("Rust", 49_999), ("C", 50_001)], &[]);
        assert!(kinds(&half).contains(&SignalKind::MemorySafetyLanguage));
        assert!(!kinds(&short).contains(&SignalKind::MemorySafetyLanguage));
        assert_eq!(
            value_of(&half, SignalKind::MemorySafetyLanguage),
            Some("Rust is 50% of the code".to_string())
        );
        assert_eq!(
            value_of(
                &facts_with(&[("Rust", 60_000), ("C", 40_000)], &[]),
                SignalKind::MemorySafetyLanguage
            ),
            Some("Rust is 60% of the code".to_string())
        );
    }

    /// ADR-015 D2: type-safety counts the statically typed languages
    /// TOGETHER, and names each one it counted. A garbage-collected language
    /// is statically typed but is not static memory safety (ADR-015 §4).
    #[test]
    fn statically_typed_languages_count_together_and_are_named() {
        let polyglot = facts_with(&[("Go", 60_000), ("Java", 24_000), ("Shell", 16_000)], &[]);
        assert_eq!(
            value_of(&polyglot, SignalKind::StaticTypeSafetyLanguage),
            Some("Go and Java are 84% of the code".to_string())
        );
        // A language without one byte of code is not named.
        let with_an_empty_one = facts_with(&[("Go", 60_000), ("Java", 0)], &[]);
        assert_eq!(
            value_of(&with_an_empty_one, SignalKind::StaticTypeSafetyLanguage),
            Some("Go is 100% of the code".to_string())
        );
        assert!(!kinds(&polyglot).contains(&SignalKind::MemorySafetyLanguage));
        // C and C++ accept unsafe casts, so they are not in the list.
        let unsafe_casts = facts_with(&[("C", 90_000), ("Rust", 10_000)], &[]);
        assert!(!kinds(&unsafe_casts).contains(&SignalKind::StaticTypeSafetyLanguage));
        // MIGRATED from I1 ("TypeScript does not count for type-safety until
        // I2 ships", ADR-015 D2): TypeScript counts now, but only where the
        // root tsconfig was READ and its compiler is strict.
        let typescript = facts_with(
            &[("TypeScript", 80_000), ("CSS", 20_000)],
            &["tsconfig.json"],
        );
        assert!(!kinds(&typescript).contains(&SignalKind::StaticTypeSafetyLanguage));
        let strictly_typed = RepoFacts {
            contents: crate::FileContents::Read(std::collections::BTreeMap::from([(
                "tsconfig.json".to_string(),
                "{\"compilerOptions\": {\"strict\": true}}".to_string(),
            )])),
            ..facts_with(
                &[("TypeScript", 80_000), ("CSS", 20_000)],
                &["tsconfig.json"],
            )
        };
        assert_eq!(
            value_of(&strictly_typed, SignalKind::StaticTypeSafetyLanguage),
            Some("TypeScript is 80% of the code".to_string())
        );
        // The inference links the file that decided it (ADR-015 D2).
        assert_eq!(
            detect_signals(&strictly_typed)
                .into_iter()
                .find(|s| s.kind == SignalKind::StaticTypeSafetyLanguage)
                .map(|s| s.source_url),
            Some("https://github.com/acme/widget/blob/main/tsconfig.json".to_string())
        );
    }

    /// ADR-015 D2, Place: a lockfile counts at the root only, and
    /// `flake.lock` never — it can cover the Nix shell alone. `pixi.lock`
    /// pins the repo's own environment and counts (ADR-015 D2, I2b).
    #[test]
    fn a_lockfile_counts_at_the_root_only() {
        let root = facts_with(&[], &["Cargo.lock", "src/main.rs"]);
        assert_eq!(
            value_of(&root, SignalKind::DependencyManifestPinned),
            Some("Cargo.lock committed (pinned dependencies)".to_string())
        );
        let pixi = facts_with(&[], &["pixi.toml", "pixi.lock"]);
        assert_eq!(
            value_of(&pixi, SignalKind::DependencyManifestPinned),
            Some("pixi.lock committed (pinned dependencies)".to_string())
        );
        for refused in [
            vec!["examples/demo/pixi.lock"],
            vec!["examples/demo/Cargo.lock"],
            vec!["flake.nix", "flake.lock"],
            vec!["tests/fixtures/package-lock.json"],
        ] {
            let facts = facts_with(&[], &refused);
            assert!(
                !kinds(&facts).contains(&SignalKind::DependencyManifestPinned),
                "{refused:?}"
            );
        }
    }

    /// ADR-015 D2: documents agreed before the code live in one of five
    /// folders, at the root or in `docs/`, and hold documents. A `docs/`
    /// folder, a decision record and a folder of pictures are none of that.
    #[test]
    fn documentation_first_reads_the_folders_its_definition_names() {
        for accepted in [
            "specifications/0001-wire-format.md",
            "docs/rfcs/0001-wire-format.rst",
            "proposals/0001-wire-format.adoc",
            "openspec/0001-wire-format.md",
            "specs/0001-wire-format.md",
        ] {
            let facts = facts_with(&[], &[accepted]);
            assert!(
                kinds(&facts).contains(&SignalKind::DocsPresentAndSubstantial),
                "{accepted}"
            );
        }
        for refused in [
            // Deeper than docs/ does not count.
            "docs/design/specifications/0001-wire.md",
            // `spec/` is a common test folder.
            "spec/wire_format.md",
            // A folder of pictures is no written contract.
            "specifications/diagram.png",
            // A page that introduces the folder agrees nothing itself.
            "rfcs/index.md",
            "docs/proposals/README.md",
            "rfcs/template.md",
            // Documentation that exists, not documentation that came first.
            "docs/guide.md",
            "docs/adrs/001-init.md",
            "README.md",
        ] {
            let facts = facts_with(&[], &[refused]);
            assert!(
                !kinds(&facts).contains(&SignalKind::DocsPresentAndSubstantial),
                "{refused}"
            );
        }
    }

    /// ADR-015 D2: five provisioning tools, outside the excluded places. A
    /// Dockerfile, a dev container and an example provision nothing.
    #[test]
    fn infrastructure_as_code_reads_provisioning_manifests_in_places_that_count() {
        for accepted in [
            "infra/main.tf",
            "infra/main.bicep",
            "Pulumi.yaml",
            "Pulumi.yml",
            "k8s/kustomization.yaml",
            "charts/app/Chart.yaml",
        ] {
            let facts = facts_with(&[], &[accepted]);
            assert!(
                kinds(&facts).contains(&SignalKind::InfrastructureAsCodeManifest),
                "{accepted}"
            );
        }
        for refused in [
            "Dockerfile",
            "src/pulumi.ts",
            ".devcontainer/devcontainer.json",
            "tests/infra/main.tf",
            "examples/k8s/kustomization.yaml",
            "flake.nix",
            "deploy/README.md",
        ] {
            let facts = facts_with(&[], &[refused]);
            assert!(
                !kinds(&facts).contains(&SignalKind::InfrastructureAsCodeManifest),
                "{refused}"
            );
        }
    }

    /// ADR-015 D2: an OpenAPI file or a lexicon is a published contract; a
    /// `.proto` file needs a root `buf.yaml` or a root `proto/`/`api/`
    /// folder, so messages inside a transport or a test do not count.
    #[test]
    fn api_first_reads_published_contracts_only() {
        for accepted in [
            vec!["openapi.yaml"],
            // Two folders deep is still the repo's own contract.
            vec!["api/v1/openapi.yaml"],
            vec!["lexicons/org/openlore/claim.json"],
            vec!["buf.yaml", "rpc/wire.proto"],
            vec!["proto/wire.proto"],
            vec!["api/wire.proto"],
        ] {
            let facts = facts_with(&[], &accepted);
            assert!(
                kinds(&facts).contains(&SignalKind::ContractFirstSchema),
                "{accepted:?}"
            );
        }
        for refused in [
            vec!["tests/rpc/wire.proto", "src/transport/internal.proto"],
            vec!["examples/openapi.yaml"],
            // Three folders deep describes one module.
            vec!["modules/billing/v1/openapi.yaml"],
            vec!["lexicons/README.md"],
            vec!["e2e/openapi.yaml"],
            vec!["vendored/proto/wire.proto"],
        ] {
            let facts = facts_with(&[], &refused);
            assert!(
                !kinds(&facts).contains(&SignalKind::ContractFirstSchema),
                "{refused:?}"
            );
        }
    }

    /// ADR-015 D2: feature files count with step definitions — a file in a
    /// `steps` or `step_definitions` folder, or a stem ending in step/steps.
    #[test]
    fn bdd_needs_feature_files_and_the_steps_that_run_them() {
        for accepted in [
            vec!["features/checkout.feature", "features/steps/checkout.rs"],
            vec!["features/checkout.feature", "step_definitions/checkout.ts"],
            vec!["features/checkout.feature", "src/checkout_steps.rs"],
        ] {
            let facts = facts_with(&[], &accepted);
            assert!(
                kinds(&facts).contains(&SignalKind::BddFeatureSpecs),
                "{accepted:?}"
            );
        }
        for refused in [
            vec!["features/checkout.feature", "src/main.rs"],
            // A document runs no steps.
            vec!["features/checkout.feature", "docs/next-steps.md"],
            vec!["docs/features/legacy.feature", "features/steps/checkout.rs"],
        ] {
            let facts = facts_with(&[], &refused);
            assert!(
                !kinds(&facts).contains(&SignalKind::BddFeatureSpecs),
                "{refused:?}"
            );
        }
    }

    /// ADR-015 D2, Silence (MIGRATED from I1, where these rules had no
    /// evidence to read): with the file CONTENTS unread, the rules that read
    /// them say nothing — however much the old rules read into these paths.
    #[test]
    fn the_rules_that_read_file_contents_stay_silent_until_the_contents_are_read() {
        let tempting = facts_with(
            &[("Rust", 95_000), ("Shell", 5_000)],
            &[
                "flake.nix",
                "flake.lock",
                "rust-toolchain.toml",
                "mise.toml",
                ".github/workflows/ci.yml",
                "tests/smoke.rs",
                "CHANGELOG.md",
                "README.md",
            ],
        );
        for silent in [
            SignalKind::ReproducibleBuildConfig,
            SignalKind::SemverAndChangelog,
            SignalKind::TestRatioOrCiMatrix,
            SignalKind::DocsPresentAndSubstantial,
            SignalKind::SecuritySupplyChainConfig,
        ] {
            assert!(!kinds(&tempting).contains(&silent), "{silent:?}");
        }
    }

    /// ADR-015 D2, Silence: nothing counted, nothing listed, nothing said.
    #[test]
    fn a_repo_nothing_was_read_about_fires_nothing() {
        assert!(detect_signals(&RepoFacts::default()).is_empty());
        assert!(detect_signals(&facts_with(&[], &[])).is_empty());
    }

    proptest! {
        /// ADR-015 §7 `pageIsProved`: removing evidence never ADDS an
        /// inference. Universe: an arbitrary subset of a repo's files, the
        /// CONTENTS of the files that were read, its published TAGS and its
        /// language counts — dropping any of them only ever leaves the same
        /// signals or fewer.
        #[test]
        fn removing_evidence_never_adds_an_inference(
            keep in proptest::collection::vec(any::<bool>(), 12),
            keep_languages in any::<bool>(),
            keep_files in proptest::collection::vec(any::<bool>(), 4),
            keep_tags in proptest::collection::vec(any::<bool>(), 3),
            keep_contents in any::<bool>(),
        ) {
            let every_path = [
                "Cargo.lock",
                "specifications/0001-wire-format.md",
                "openapi.yaml",
                "infra/main.tf",
                "features/checkout.feature",
                "features/steps/checkout.rs",
                ".github/workflows/codeql.yml",
                "buf.yaml",
                "rpc/wire.proto",
                "examples/demo/Cargo.lock",
                "spec/wire_format.md",
                "src/main.rs",
            ];
            let languages: &[(&str, u64)] = &[("Rust", 95_000), ("Shell", 5_000)];
            // Every content rule's evidence, so dropping any of it is
            // observable: a workflow that runs tests and a scanner and fixes
            // the build output, a strict tsconfig, and a SemVer promise.
            let every_file: [(&str, &str); 4] = [
                (
                    ".github/workflows/ci.yml",
                    "on: push\nenv:\n  SOURCE_DATE_EPOCH: '0'\njobs:\n  verify:\n    \
                     steps:\n      - run: cargo test --locked\n      \
                     - uses: github/codeql-action/analyze@v3\n",
                ),
                ("tsconfig.json", "{\"compilerOptions\": {\"strict\": true}}"),
                (
                    "README.md",
                    "# widget\n\nThis project follows Semantic Versioning.\n",
                ),
                (".changeset/config.json", "{\"commit\": false}"),
            ];
            let every_tag = ["v1.0.0", "v1.1.0", "v1.2.0"];
            let all_contents = |pairs: Vec<(&str, &str)>| {
                crate::FileContents::Read(
                    pairs
                        .into_iter()
                        .map(|(path, text)| (path.to_string(), text.to_string()))
                        .collect(),
                )
            };
            let whole = RepoFacts {
                tags: every_tag.iter().map(|t| (*t).to_string()).collect(),
                contents: all_contents(every_file.to_vec()),
                ..facts_with(languages, &every_path)
            };
            let fewer_paths: Vec<&str> = every_path
                .iter()
                .zip(keep.iter())
                .filter(|(_, keep)| **keep)
                .map(|(path, _)| *path)
                .collect();
            let fewer_files: Vec<(&str, &str)> = every_file
                .iter()
                .zip(keep_files.iter())
                .filter(|(_, keep)| **keep)
                .map(|(file, _)| *file)
                .collect();
            let fewer = RepoFacts {
                tags: every_tag
                    .iter()
                    .zip(keep_tags.iter())
                    .filter(|(_, keep)| **keep)
                    .map(|(tag, _)| (*tag).to_string())
                    .collect(),
                // Dropping the read itself is the largest removal there is.
                contents: if keep_contents {
                    all_contents(fewer_files)
                } else {
                    crate::FileContents::NotRead
                },
                ..facts_with(
                    if keep_languages { languages } else { &[] },
                    &fewer_paths,
                )
            };
            let whole_kinds = kinds(&whole);
            for kind in kinds(&fewer) {
                prop_assert!(
                    whole_kinds.contains(&kind),
                    "{kind:?} fired on less evidence than it did on all of it"
                );
            }
        }

        /// ADR-015 D2: each rule gives AT MOST ONE signal, whatever the repo
        /// holds — a reader never meets the same philosophy twice from the
        /// same rule.
        #[test]
        fn each_rule_gives_at_most_one_signal(
            tree_paths in proptest::collection::vec("[A-Za-z0-9_./-]{1,32}", 0..12),
            language_bytes in proptest::collection::vec(("[A-Za-z#+]{1,12}", 0u64..100_000), 0..5),
            source_url in arb_source_url(),
        ) {
            let facts = RepoFacts {
                source_url,
                default_branch: Some("main".to_string()),
                language_bytes,
                tree_paths,
                ..Default::default()
            };
            let mut seen: Vec<SignalKind> = Vec::new();
            for kind in kinds(&facts) {
                prop_assert!(!seen.contains(&kind), "{kind:?} fired twice");
                seen.push(kind);
            }
        }

        /// Quint INV-1 & INV-2 projection: over arbitrary topics, language
        /// counts and file lists, every derived candidate resolves to a
        /// seeded philosophy (KPI-PV-6), carries the default 0.25 confidence
        /// (I-SCR-3), and names public evidence a reader can open (I-SCR-4).
        #[test]
        fn detection_only_emits_seeded_auditable_uninflated_candidates(
            topics in proptest::collection::vec("[a-z0-9-]{1,24}", 0..6),
            language_bytes in proptest::collection::vec(("[A-Za-z#+]{1,12}", 0u64..100_000), 0..4),
            tree_paths in proptest::collection::vec("[A-Za-z0-9_./-]{1,32}", 0..8),
            truncated in any::<bool>(),
            source_url in arb_source_url(),
        ) {
            let facts = RepoFacts {
                source_url: source_url.clone(),
                default_branch: Some("main".to_string()),
                topics,
                language_bytes,
                tree_paths,
                tree_truncated: truncated,
                ..Default::default()
            };
            let mapping = crate::load_mapping(crate::EMBEDDED_MAPPING_YAML)
                .expect("embedded SSOT mapping parses");
            let signals = detect_signals(&facts);
            let candidates = crate::derive_candidates("github:owner/repo", &signals, &mapping);
            for c in &candidates {
                prop_assert!(
                    lexicon::philosophy::find(&c.object).is_some(),
                    "unseeded candidate emitted: {}",
                    c.object
                );
                prop_assert!((c.confidence - 0.25).abs() < f64::EPSILON);
                prop_assert!(!c.source_signals().is_empty());
                prop_assert!(c.evidence.iter().all(|u| u.starts_with("https://github.com/")));
            }
        }
    }

    #[test]
    fn blood_at_half_or_more_fires_memory_safety_and_type_safety() {
        let reported = vec![("C".to_string(), 4_600_000), ("Shell".to_string(), 800_000)];
        let tree_bytes = vec![("Blood".to_string(), 10_000_000)];
        let merged = supplement_languages(reported, &tree_bytes);
        assert_eq!(merged[0], ("Blood".to_string(), 10_000_000));

        let facts = RepoFacts {
            source_url: "https://github.com/anomalyco/blood".to_string(),
            language_bytes: merged,
            ..Default::default()
        };
        let detected = kinds(&facts);
        assert!(detected.contains(&SignalKind::MemorySafetyLanguage));
        assert!(detected.contains(&SignalKind::StaticTypeSafetyLanguage));
    }

    #[test]
    fn supplement_languages_does_not_double_count_when_forge_reports_blood() {
        let reported = vec![
            ("Blood".to_string(), 9_000_000),
            ("C".to_string(), 1_000_000),
        ];
        let tree_bytes = vec![("Blood".to_string(), 10_000_000)];
        let merged = supplement_languages(reported.clone(), &tree_bytes);
        assert_eq!(
            merged, reported,
            "once a forge reports Blood directly, tree bytes are ignored"
        );
    }

    #[test]
    fn uncounted_tree_language_counts_blood_outside_excluded_places() {
        assert_eq!(
            uncounted_tree_language("compiler/main.blood"),
            Some("Blood")
        );
        assert_eq!(uncounted_tree_language("examples/hello.blood"), None);
        assert_eq!(uncounted_tree_language("tests/foo.blood"), None);
        assert_eq!(uncounted_tree_language("docs/guide.blood"), None);
        assert_eq!(uncounted_tree_language("src/lib.rs"), None);
    }
}
