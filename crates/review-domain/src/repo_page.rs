//! The public repo page's projection and states (ADR-014 D6, D7). PURE:
//! GitHub's answers in, what a visitor may see out.
//!
//! The page shows two things that must never be mistaken for each other: a
//! repo's public details, and what OpenLore INFERRED from public signals.
//! An inference names no author and carries no confidence, so nothing here
//! projects one (D7). Nothing in this module can read private state: it
//! never sees a suggestion, a queue or a store row — only a
//! [`RepoProfile`] and the candidates the pure derivation made from public
//! signals.

use ports::{CandidateClaim, GithubError, RepoProfile};

use crate::philosophy_slug;
use crate::views::safe_http_url;

/// Public repo details, ready to render: every external URL already
/// admitted by [`safe_http_url`], the last push already a date (ADR-014 D8,
/// D9). Its own fields, never GitHub's raw body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoCard {
    /// `owner/name` as GitHub serves it NOW (a renamed repo shows under its
    /// current name, ADR-014 D3).
    pub full_name: String,
    pub owner_login: String,
    pub description: Option<String>,
    /// The repo's website, only when it is an `http(s)` address.
    pub homepage: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    /// The licence's SPDX id, when GitHub identified one.
    pub license: Option<String>,
    pub stars: u64,
    pub forks: u64,
    /// The last push as its date (`2026-09-01`), never a timestamp.
    pub last_push_date: Option<String>,
    pub owner_avatar_url: Option<String>,
    /// Where the repo itself lives.
    pub html_url: String,
    pub inferred: Inferred,
}

/// What the scan of public signals produced, or that it did not finish
/// (ADR-014 D6): a failure is NEVER shown as "none inferred".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inferred {
    Scanned(Vec<InferredPhilosophy>),
    Unavailable,
}

/// One philosophy the scanner inferred, with the signals that produced it.
/// No author and no confidence: every inference carries the same default,
/// which shown as a number would look like a measurement (ADR-014 D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredPhilosophy {
    /// `dependency-pinning` of `org.openlore.philosophy.dependency-pinning`.
    pub slug: String,
    pub signals: Vec<InferredSignal>,
}

/// One public signal behind an inference: what was seen, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredSignal {
    /// The signal in the scanner's own words ("Cargo.lock committed").
    pub value: String,
    /// The public GitHub URL evidencing it, when it is an `http(s)` one.
    pub evidence_url: Option<String>,
}

/// What the page answers (ADR-014 D6). A repo GitHub does not serve is not
/// a state here: it has its own "not found" answer, which tells nothing
/// apart about a missing and a private repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoPageState {
    Found(Box<RepoCard>),
    Unavailable(ScanRefusal),
}

/// Why no page could be built now, each with a cause time removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanRefusal {
    /// The hour's public allowance is spent, or GitHub's budget is at the
    /// floor: nothing was asked of GitHub.
    Busy,
    /// GitHub did not answer (down, rate limited, or a body we cannot read),
    /// or its last answer said our requests are used up until its reset.
    GithubUnreachable,
}

/// What GitHub's answer to the DETAILS read means for the page (ADR-014 D6,
/// law `failuresAreNamed`). Exhaustive over [`GithubError`] with no wildcard
/// arm, so a new failure mode cannot silently become "not found".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailsOutcome {
    /// GitHub answered that no public repo is there (missing, or private:
    /// the public API cannot tell them apart).
    Gone,
    /// GitHub gave no answer at all. Never "not found", never "none".
    Unreachable,
}

/// Classify one failed details read. PURE.
pub fn details_outcome(error: &GithubError) -> DetailsOutcome {
    match error {
        GithubError::NotFound { .. } | GithubError::NotPublic { .. } => DetailsOutcome::Gone,
        GithubError::RateLimited { .. }
        | GithubError::TokenRejected
        | GithubError::Network(_)
        | GithubError::ApiShape(_)
        | GithubError::ContributorsUnavailable { .. } => DetailsOutcome::Unreachable,
    }
}

/// Project the candidates the pure derivation made from public signals into
/// what the inferred section shows, in the order the derivation produced
/// them. PURE.
pub fn inferred_from(candidates: &[CandidateClaim]) -> Inferred {
    Inferred::Scanned(
        candidates
            .iter()
            .map(|candidate| InferredPhilosophy {
                slug: philosophy_slug(&candidate.object).to_string(),
                signals: candidate
                    .source_signals()
                    .iter()
                    .map(|signal| InferredSignal {
                        value: signal.value.clone(),
                        evidence_url: safe_http_url(&signal.source_url),
                    })
                    .collect(),
            })
            .collect(),
    )
}

/// The date of an RFC 3339 instant (`2026-09-01T00:00:00Z` -> `2026-09-01`),
/// or `None` when GitHub served something else. PURE.
fn push_date(pushed_at: Option<&String>) -> Option<String> {
    let at = pushed_at?.trim();
    let date = at.split('T').next().unwrap_or_default();
    let shaped = date.len() == 10
        && date.chars().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        });
    shaped.then(|| date.to_string())
}

/// Project one public repo and its inferences into the card the page
/// renders. Every external URL passes [`safe_http_url`], so a `javascript:`
/// website is simply not there to render (ADR-014 D8). PURE.
pub fn repo_card(profile: &RepoProfile, inferred: Inferred) -> RepoCard {
    RepoCard {
        html_url: format!("https://github.com/{}", profile.facts.full_name),
        full_name: profile.facts.full_name.clone(),
        owner_login: profile.facts.owner_login.clone(),
        description: profile.description.clone(),
        homepage: profile.homepage.as_deref().and_then(safe_http_url),
        language: profile.language.clone(),
        topics: profile.topics.clone(),
        license: profile.license.clone(),
        stars: profile.stars,
        forks: profile.forks,
        last_push_date: push_date(profile.pushed_at.as_ref()),
        owner_avatar_url: profile.owner_avatar_url.as_deref().and_then(safe_http_url),
        inferred,
    }
}

// -----------------------------------------------------------------------------
// The in-memory cache of complete public scans (ADR-014 D5), as a VALUE
// -----------------------------------------------------------------------------

/// How long a public scan may be shown (ADR-014 D5).
pub const PUBLIC_SCAN_LIFETIME_SECS: u64 = 15 * 60;

/// How many repos the public scan cache holds; the oldest goes out first.
pub const PUBLIC_SCAN_CACHE_LIMIT: usize = 256;

/// The cache key of a requested repo: its name in lower case, so the same
/// repo asked for in any letter case is the same entry (ADR-014 D5). PURE.
pub fn scan_key(owner: &str, name: &str) -> String {
    format!("{owner}/{name}").to_ascii_lowercase()
}

/// A scan the cache may hold: one whose inferences actually came back.
/// There is no other way to build one, so a temporary failure cannot be
/// cached and later shown as what the repo is (ADR-014 D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteScan(Box<RepoCard>);

impl CompleteScan {
    /// `Some` only when the card's inferences were scanned; a card whose
    /// scan failed is not a complete scan.
    pub fn of(card: RepoCard) -> Option<Self> {
        matches!(card.inferred, Inferred::Scanned(_)).then(|| Self(Box::new(card)))
    }

    pub fn card(&self) -> &RepoCard {
        &self.0
    }
}

/// One held scan and when it was stored.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeldScan {
    key: String,
    stored_at: u64,
    scan: CompleteScan,
}

/// The public scans held in memory, oldest first. A value: the composition
/// root holds it and the clock, every decision is here (ADR-014 D5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanCache {
    held: Vec<HeldScan>,
}

impl ScanCache {
    /// The scan for `key` when it is younger than
    /// [`PUBLIC_SCAN_LIFETIME_SECS`]; an older one is never shown. PURE.
    pub fn fresh(&self, key: &str, now: u64) -> Option<&RepoCard> {
        self.held
            .iter()
            .find(|held| {
                held.key == key && now.saturating_sub(held.stored_at) < PUBLIC_SCAN_LIFETIME_SECS
            })
            .map(|held| held.scan.card())
    }

    /// The cache with `scan` stored for `key` at `now`: any entry of that
    /// key is replaced, scans past their lifetime are dropped, and the
    /// oldest go out until at most [`PUBLIC_SCAN_CACHE_LIMIT`] remain. PURE.
    pub fn stored(self, key: String, scan: CompleteScan, now: u64) -> Self {
        let mut held: Vec<HeldScan> = self
            .held
            .into_iter()
            .filter(|held| {
                held.key != key && now.saturating_sub(held.stored_at) < PUBLIC_SCAN_LIFETIME_SECS
            })
            .collect();
        held.push(HeldScan {
            key,
            stored_at: now,
            scan,
        });
        let over = held.len().saturating_sub(PUBLIC_SCAN_CACHE_LIMIT);
        held.drain(..over);
        Self { held }
    }

    /// How many scans are held (the cap's observation).
    #[cfg(test)]
    fn held_count(&self) -> usize {
        self.held.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn facts(full_name: &str) -> ports::RepoFacts {
        ports::RepoFacts {
            repo_id: 913_477_201,
            full_name: full_name.to_string(),
            owner_id: 4_210_001,
            owner_login: full_name.split('/').next().unwrap_or_default().to_string(),
            owner_kind: ports::RepoOwnerKind::User,
            fork: false,
            archived: false,
        }
    }

    fn profile(full_name: &str) -> RepoProfile {
        RepoProfile {
            facts: facts(full_name),
            description: Some("Tide models".to_string()),
            homepage: None,
            language: Some("Rust".to_string()),
            topics: vec!["oceanography".to_string()],
            license: Some("MIT".to_string()),
            stars: 120,
            forks: 17,
            pushed_at: Some("2026-09-01T00:00:00Z".to_string()),
            owner_avatar_url: None,
        }
    }

    fn scanned_card(full_name: &str) -> RepoCard {
        repo_card(&profile(full_name), Inferred::Scanned(Vec::new()))
    }

    fn signal(kind: ports::SignalKind, value: &str, source_url: &str) -> ports::Signal {
        ports::Signal {
            kind,
            value: value.to_string(),
            source_url: source_url.to_string(),
        }
    }

    /// Law `failuresAreNamed` (ADR-014 §6): the exhaustive table over every
    /// `GithubError`. Only GitHub's own "no public repo there" is `Gone`;
    /// every other failure is named as no answer, never as "not found".
    // bypass: a closed error set; one row per variant IS the universe.
    #[test]
    fn only_a_gone_answer_is_gone_and_every_other_failure_is_unreachable() {
        let target = || "priyaraman/tidepool".to_string();
        for (error, expected) in [
            (
                GithubError::NotFound { target: target() },
                DetailsOutcome::Gone,
            ),
            (
                GithubError::NotPublic { target: target() },
                DetailsOutcome::Gone,
            ),
            (
                GithubError::RateLimited {
                    authenticated: true,
                },
                DetailsOutcome::Unreachable,
            ),
            (
                GithubError::RateLimited {
                    authenticated: false,
                },
                DetailsOutcome::Unreachable,
            ),
            (GithubError::TokenRejected, DetailsOutcome::Unreachable),
            (
                GithubError::Network("connection refused".to_string()),
                DetailsOutcome::Unreachable,
            ),
            (
                GithubError::ApiShape("unexpected HTTP status 503".to_string()),
                DetailsOutcome::Unreachable,
            ),
            (
                GithubError::ContributorsUnavailable {
                    target: target(),
                    reason: "too large".to_string(),
                },
                DetailsOutcome::Unreachable,
            ),
        ] {
            assert_eq!(details_outcome(&error), expected, "{error:?}");
            assert_eq!(
                details_outcome(&error) == DetailsOutcome::Gone,
                error.is_gone(),
                "{error:?} must agree with GitHub's own gone answer"
            );
        }
    }

    /// The last push reads as a date; anything else GitHub might serve is
    /// shown as no date at all, never as a timestamp.
    #[test]
    fn the_last_push_is_projected_as_a_date_or_nothing() {
        let date_of = |pushed_at: Option<&str>| {
            repo_card(
                &RepoProfile {
                    pushed_at: pushed_at.map(str::to_string),
                    ..profile("priyaraman/tidepool")
                },
                Inferred::Unavailable,
            )
            .last_push_date
        };
        assert_eq!(
            date_of(Some("2026-09-01T00:00:00Z")).as_deref(),
            Some("2026-09-01")
        );
        assert_eq!(date_of(Some("2026-09-01")).as_deref(), Some("2026-09-01"));
        for odd in ["", "yesterday", "2026-9-1T00:00:00Z", "20260901"] {
            assert_eq!(date_of(Some(odd)), None, "{odd:?}");
        }
        assert_eq!(date_of(None), None);
    }

    /// ADR-014 D8 (law `shownLinksAreHttp`, the `safe_http_url` property
    /// extended to `RepoCard`). Universe: every website and avatar scheme.
    /// Only `http(s)` reaches the card.
    #[test]
    fn only_http_websites_and_avatars_reach_the_card() {
        for unsafe_url in [
            "javascript:alert(1)",
            "data:text/html;base64,PHM+",
            "file:///etc/passwd",
            "ftp://example.test/x",
            "//example.test/x",
            "",
        ] {
            let card = repo_card(
                &RepoProfile {
                    homepage: Some(unsafe_url.to_string()),
                    owner_avatar_url: Some(unsafe_url.to_string()),
                    ..profile("priyaraman/tidepool")
                },
                Inferred::Unavailable,
            );
            assert_eq!(card.homepage, None, "{unsafe_url}");
            assert_eq!(card.owner_avatar_url, None, "{unsafe_url}");
        }
        let card = repo_card(
            &RepoProfile {
                homepage: Some("https://tidepool.example/docs".to_string()),
                owner_avatar_url: Some(
                    "https://avatars.githubusercontent.com/u/4210001".to_string(),
                ),
                ..profile("priyaraman/tidepool")
            },
            Inferred::Unavailable,
        );
        assert_eq!(
            card.homepage.as_deref(),
            Some("https://tidepool.example/docs")
        );
        assert!(card.owner_avatar_url.is_some());
    }

    /// Law `inferencesArePublicOnly` (ADR-014 §6): an inference is exactly
    /// what the public signals gave — one row per candidate, its slug, its
    /// signals in order, and no other philosophy.
    #[test]
    fn every_inference_comes_from_the_signals_that_produced_it() {
        let mapping = scraper_domain::load_mapping(scraper_domain::EMBEDDED_MAPPING_YAML)
            .expect("the embedded SSOT mapping");
        let signals = vec![
            signal(
                ports::SignalKind::DependencyManifestPinned,
                "Cargo.lock committed",
                "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock",
            ),
            signal(
                ports::SignalKind::MemorySafetyLanguage,
                "primary language Rust",
                "javascript:alert(1)",
            ),
        ];
        let candidates =
            scraper_domain::derive_candidates("github:priyaraman/tidepool", &signals, &mapping);
        let Inferred::Scanned(inferred) = inferred_from(&candidates) else {
            panic!("a finished scan is Scanned");
        };
        assert_eq!(
            inferred.iter().map(|i| i.slug.as_str()).collect::<Vec<_>>(),
            ["dependency-pinning", "memory-safety"]
        );
        assert_eq!(
            inferred[0].signals,
            [InferredSignal {
                value: "Cargo.lock committed".to_string(),
                evidence_url: Some(
                    "https://github.com/priyaraman/tidepool/blob/main/Cargo.lock".to_string()
                ),
            }]
        );
        // An evidence URL that is not an http(s) address is not linked, and
        // its signal is still named.
        assert_eq!(inferred[1].signals[0].evidence_url, None);
        assert_eq!(inferred[1].signals[0].value, "primary language Rust");
        // No signal, no inference: the scan finished and found nothing.
        assert_eq!(inferred_from(&[]), Inferred::Scanned(Vec::new()));
    }

    /// Only a finished scan can be cached: a card whose scan failed cannot
    /// be made into a [`CompleteScan`] at all.
    #[test]
    fn a_failed_scan_cannot_be_cached() {
        let failed = repo_card(&profile("priyaraman/tidepool"), Inferred::Unavailable);
        assert_eq!(CompleteScan::of(failed), None);
        assert!(CompleteScan::of(scanned_card("priyaraman/tidepool")).is_some());
    }

    /// The key is the requested name in lower case, so any letter case of
    /// the same repo is one entry.
    #[test]
    fn the_key_is_the_requested_name_in_lower_case() {
        assert_eq!(scan_key("PriyaRaman", "TidePool"), "priyaraman/tidepool");
        assert_eq!(scan_key("priyaraman", "tidepool"), "priyaraman/tidepool");
    }

    /// The edge of `shownScanIsFresh`, which random ages seldom hit: at
    /// exactly 15 minutes a scan is no longer shown, and storing another
    /// repo then drops it.
    #[test]
    fn a_scan_is_gone_at_exactly_fifteen_minutes() {
        let scan = |name: &str| CompleteScan::of(scanned_card(name)).expect("a finished scan");
        let tidepool = "priyaraman/tidepool";
        let cache = ScanCache::default().stored(tidepool.to_string(), scan(tidepool), 1_000);
        let edge = 1_000 + PUBLIC_SCAN_LIFETIME_SECS;
        assert!(cache.fresh(tidepool, edge - 1).is_some());
        assert!(cache.fresh(tidepool, edge).is_none());
        let ferrite = "dvolkov/ferrite";
        let before = cache
            .clone()
            .stored(ferrite.to_string(), scan(ferrite), edge - 1);
        assert_eq!(before.held_count(), 2);
        let after = cache.stored(ferrite.to_string(), scan(ferrite), edge);
        assert_eq!(after.held_count(), 1);
    }

    proptest! {
        /// Law `shownScanIsFresh` (ADR-014 §6). Universe: a scan stored at
        /// any moment, read at any later one. It is shown exactly while it
        /// is under 15 minutes old, and never under another key.
        #[test]
        fn a_scan_shows_only_while_it_is_under_fifteen_minutes_old(
            stored_at in 0u64..100_000,
            age in 0u64..3_600,
        ) {
            let now = stored_at + age;
            let cache = ScanCache::default().stored(
                "priyaraman/tidepool".to_string(),
                CompleteScan::of(scanned_card("priyaraman/tidepool")).expect("a finished scan"),
                stored_at,
            );
            prop_assert_eq!(
                cache.fresh("priyaraman/tidepool", now).is_some(),
                age < PUBLIC_SCAN_LIFETIME_SECS
            );
            prop_assert!(cache.fresh("dvolkov/ferrite", now).is_none());
        }

        /// ADR-014 D5. Universe: any run of stored repos. The cache holds at
        /// most 256, the newest 256 keys are the ones held, and storing the
        /// same key again replaces its entry rather than adding one.
        #[test]
        fn the_cache_holds_at_most_two_hundred_and_fifty_six_repos_oldest_out_first(
            keys in prop::collection::vec(0usize..300, 0..400),
        ) {
            let mut cache = ScanCache::default();
            let mut now = 1_000u64;
            let mut expected: Vec<String> = Vec::new();
            for key in keys {
                let key = format!("owner/repo{key}");
                now += 1;
                cache = cache.stored(
                    key.clone(),
                    CompleteScan::of(scanned_card(&key)).expect("a finished scan"),
                    now,
                );
                expected.retain(|held| *held != key);
                expected.push(key);
                let over = expected.len().saturating_sub(PUBLIC_SCAN_CACHE_LIMIT);
                expected.drain(..over);
                prop_assert_eq!(cache.held_count(), expected.len());
                prop_assert!(cache.held_count() <= PUBLIC_SCAN_CACHE_LIMIT);
            }
            for key in &expected {
                prop_assert!(cache.fresh(key, now).is_some(), "{} went out early", key);
            }
        }

        /// Universe: a repo read under any letter case. The card always
        /// names the repo as GitHub does, and the key is its lower case, so
        /// a second visitor typing another case is served the same scan.
        #[test]
        fn a_card_names_the_repo_as_github_does_whatever_case_was_asked_for(
            asked_upper in any::<bool>(),
        ) {
            let card = scanned_card("priyaraman/tidepool");
            prop_assert_eq!(&card.full_name, "priyaraman/tidepool");
            let (owner, name) = if asked_upper { ("PriyaRaman", "TidePool") } else { ("priyaraman", "tidepool") };
            let cache = ScanCache::default().stored(
                scan_key("priyaraman", "tidepool"),
                CompleteScan::of(card).expect("a finished scan"),
                10,
            );
            prop_assert!(cache.fresh(&scan_key(owner, name), 10).is_some());
        }
    }
}
