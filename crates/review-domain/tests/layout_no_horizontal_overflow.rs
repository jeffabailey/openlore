//! Layout contract: no page forces horizontal scrolling on mobile, tablet, or desktop.
//!
//! - `all_pages_include_viewport_meta_and_overflow_safe_stylesheet` runs in default CI
//!   without a browser.
//! - `all_pages_fit_horizontally_in_chromium_without_scrolling` renders every page
//!   through real headless Chromium at 320, 375, 390, 768, and 1280 px viewports and
//!   asserts `document.documentElement.scrollWidth <= window.innerWidth` on every one.

use std::collections::BTreeMap;
use std::process::Command;

use ports::claim_domain::{Confidence, Did, UnsignedClaim};
use ports::{GithubAccountProfile, PersonProfile, PublicOrg, SocialAccount};
use review_domain::lifecycle::Tally;
use review_domain::plans::{publish_plan, retract_plan, ClaimDraft};
use review_domain::public_repo::PublicRepoAnswer;
use review_domain::repo_page::{
    Contributors, Inferred, InferredPhilosophy, InferredSignal, RepoCard, RepoClaims,
    RepoPageState, ScanRefusal,
};
use review_domain::signin::PermissionMode;
use review_domain::views::*;
use review_ports::{Suggestion, SuggestionKey};

const OWNER: &str = "did:plc:ugdk4xz7im2lhb6lad6xpvfe";
const HANDLE: &str = "very-long-community-handle.bsky.social";
const CSRF: &str = "csrf-token-layout-audit";
const AT_URI: &str =
    "at://did:plc:ugdk4xz7im2lhb6lad6xpvfe/org.openlore.claim/bafyreicbrd3hjymfyqwgkfduz4tz45d75xoagphyaq53g2nokbiocjpiki";

const LONG_REPO: &str = "a-very-long-organisation-login-here/reusable-workflows-and-infrastructure";

/// A repo whose every field is long and unbroken.
fn long_repo_card() -> RepoCard {
    let unbroken = "w".repeat(120);
    RepoCard {
        scan_notice: None,
        full_name: LONG_REPO.to_string(),
        owner_login: "a-very-long-organisation-login-here".to_string(),
        description: Some(unbroken.clone()),
        homepage: Some(format!("https://example.com/{unbroken}")),
        language: Some("Rust".to_string()),
        topics: vec!["a-topic-as-long-as-github-allows-it-to-be-fifty-ch".to_string(); 6],
        license: Some("Apache-2.0".to_string()),
        stars: 1_234_567,
        forks: 98_765,
        last_push_date: Some("2026-09-01".to_string()),
        owner_avatar_url: None,
        html_url: format!("https://github.com/{LONG_REPO}"),
        inferred: Inferred::Scanned(vec![InferredPhilosophy {
            slug: "dependency-pinning".to_string(),
            signals: vec![InferredSignal {
                value: "Cargo.lock committed".to_string(),
                evidence_url: Some(format!(
                    "https://github.com/{LONG_REPO}/blob/main/{unbroken}"
                )),
            }],
        }]),
        contributors: Contributors::Listed(vec![ports::RankedContributor {
            login: LONG_LOGIN.to_string(),
            github_user_id: 5_310_002,
            rank: 1,
            contributions: 123_456,
        }]),
    }
}

/// A GitHub login as long as GitHub allows one, unbroken.
const LONG_LOGIN: &str = "a-contributor-login-of-39-characters-xx";

/// A DID longer than any handle, unbroken: the page links it whole.
const LONG_DID: &str = "did:web:a-very-long-self-hosted-identity-host.example.test";

/// One published claim by an author named only by a long DID.
fn long_repo_claims() -> RepoClaims {
    RepoClaims::Listed(vec![NetworkClaimRow {
        cid: "bafyreicbrd3hjymfyqwgkfduz4tz45d75xoagphyaq53g2nokbiocjpiki".to_string(),
        author_did: LONG_DID.to_string(),
        subject: format!("github:{LONG_REPO}"),
        object: "org.openlore.philosophy.documentation-first".to_string(),
        confidence_bp: 2500,
        is_counter: true,
    }])
}

fn signed_in(current: Option<NavSection>) -> NavChrome<'static> {
    NavChrome::SignedIn {
        handle: HANDLE,
        csrf_token: CSRF,
        current,
    }
}

fn public(current: Option<NavSection>) -> NavChrome<'static> {
    NavChrome::Public { current }
}

fn sample_claim() -> PublishedClaim {
    PublishedClaim {
        rkey: "bafyreicbrd3hjymfyqwgkfduz4tz45d75xoagphyaq53g2nokbiocjpiki".to_string(),
        subject: "github:jeffabailey/reusable-workflows-and-infrastructure".to_string(),
        object: "org.openlore.philosophy.documentation-first".to_string(),
        confidence_bp: 2500,
    }
}

fn sample_unsigned_claim() -> UnsignedClaim {
    UnsignedClaim {
        subject: "github:jeffabailey/reusable-workflows-and-infrastructure".to_string(),
        predicate: "embodiesPhilosophy".to_string(),
        object: "org.openlore.philosophy.documentation-first".to_string(),
        confidence: Confidence::from_basis_points(2500),
        evidence: vec![
            "https://github.com/jeffabailey/reusable-workflows-and-infrastructure/blob/main/README.md"
                .to_string(),
        ],
        author_did: Did(OWNER.to_string()),
        composed_at: "2026-10-04T15:02:11Z".to_string(),
        references: Vec::new(),
        reason: None,
    }
}

fn sample_suggestion() -> Suggestion {
    Suggestion {
        key: SuggestionKey {
            subject: "github:jeffabailey/reusable-workflows-and-infrastructure".to_string(),
            predicate: "embodiesPhilosophy".to_string(),
            object: "org.openlore.philosophy.documentation-first".to_string(),
        },
        confidence_bp: 2500,
        evidence: vec![
            "https://github.com/jeffabailey/reusable-workflows-and-infrastructure/blob/main/Cargo.lock"
                .to_string(),
        ],
        why: vec!["Cargo.lock pins every dependency".to_string()],
        source_repo: "jeffabailey/reusable-workflows-and-infrastructure".to_string(),
    }
}

fn sample_permit() -> ports::claim_domain::authority::SigningPermit {
    use ports::claim_domain::authority::{may_sign, OwnerProofRead, RepoRead};
    let owner_account = 4_210_001;
    let facts = ports::RepoFacts {
        repo_id: 1,
        full_name: "jeffabailey/reusable-workflows-and-infrastructure".to_string(),
        owner_id: owner_account,
        owner_login: "jeffabailey".to_string(),
        owner_kind: ports::RepoOwnerKind::User,
        fork: false,
        archived: false,
    };
    may_sign(
        OWNER,
        "github:jeffabailey/reusable-workflows-and-infrastructure",
        &[owner_account],
        RepoRead::Found(&facts),
        OwnerProofRead::Proof {
            bio: Some(OWNER),
            social_accounts: &[],
            resolutions: &[],
            oauth: ports::claim_domain::authority::OauthProof::Absent,
        },
    )
    .expect("permit")
}

fn all_rendered_pages() -> Vec<(&'static str, String)> {
    let claim = sample_claim();
    let unsigned = sample_unsigned_claim();
    let suggestion = sample_suggestion();
    let mut authorities = BTreeMap::new();
    authorities.insert(claim.subject.clone(), ClaimAuthority::OwnerVerified);
    // ADR-016 D3: a profile renders a claim only while the gate confirms
    // every repo it names, so the widest page needs that answer.
    let gate = PublicRepoAnswer::of(
        claim_repos_of(&claim)
            .names()
            .map(|name| {
                (
                    name.clone(),
                    ports::PublicRepo {
                        repo_id: 1,
                        full_name: name.full_name(),
                    },
                )
            })
            .collect(),
    );
    let content = ProfileContent::Claims(vec![claim]);
    let gh_profile = GithubAccountProfile::new(PersonProfile {
        id: 776_901,
        login: "jeffabailey".to_string(),
        name: Some("Jeff Bailey".to_string()),
        bio: Some(
            "I live and breathe software. Databases, web applications, web services, and other tools."
                .to_string(),
        ),
        company: Some("Canzan".to_string()),
        location: Some("Oregon".to_string()),
        blog: Some("https://jeffbailey.us/very-long-blog-path-for-overflow-check".to_string()),
        followers: 10,
        following: 10,
        public_repos: 5,
        avatar_url: Some("https://avatars.githubusercontent.com/u/776901?v=4".to_string()),
        twitter_username: None,
        public_gists: 0,
        created_at: None,
        html_url: "https://github.com/jeffabailey".to_string(),
    })
    .expect("profile");
    let socials = vec![
        SocialAccount {
            provider: "linkedin".to_string(),
            url: "https://www.linkedin.com/in/jeffabailey-very-long-profile-identifier/"
                .to_string(),
        },
        SocialAccount {
            provider: "bluesky".to_string(),
            url: "https://bsky.app/profile/very-long-community-handle.bsky.social".to_string(),
        },
    ];
    let orgs = vec![PublicOrg {
        login: "Nike-Inc".to_string(),
        html_url: "https://github.com/Nike-Inc".to_string(),
        avatar_url: None,
    }];
    let github_card = GithubProfileCard::Verified(Box::new(VerifiedGithubCard::from_verified(
        &gh_profile,
        &socials,
        &orgs,
        false,
    )));
    let profile_view = ProfileView {
        handle: HANDLE,
        owner_did: OWNER,
        viewer_is_owner: false,
        content: &content,
        authorities: &authorities,
        github_card: &github_card,
        gate: &gate,
    };

    let draft = ClaimDraft {
        key: suggestion.key.clone(),
        evidence: suggestion.evidence.clone(),
        confidence_bp: 2500,
    };
    let pub_plan = publish_plan(&sample_permit(), &draft, "2026-10-04T15:02:11Z").expect("plan");
    let ret_plan = retract_plan(
        OWNER,
        "bafyreicbrd3hjymfyqwgkfduz4tz45d75xoagphyaq53g2nokbiocjpiki",
        &unsigned,
        "2026-10-04T15:02:11Z",
    )
    .expect("retract plan");

    let search_hits = vec![NetworkClaimRow {
        cid: "bafyreicbrd3hjymfyqwgkfduz4tz45d75xoagphyaq53g2nokbiocjpiki".to_string(),
        author_did: OWNER.to_string(),
        subject: "github:jeffabailey/reusable-workflows-and-infrastructure".to_string(),
        object: "org.openlore.philosophy.documentation-first".to_string(),
        confidence_bp: 2500,
        is_counter: false,
    }];
    let search_found = review_domain::search_query::SearchFindings {
        dimension: "subject",
        rows: search_hits,
        ..review_domain::search_query::SearchFindings::default()
    };

    let choices = vec![
        "org.openlore.philosophy.documentation-first".to_string(),
        "org.openlore.philosophy.memory-safety".to_string(),
    ];

    vec![
        ("landing_public", landing_page(PermissionMode::Granular, None)),
        ("about_public", about_page_with_nav(public(Some(NavSection::About)))),
        ("about_signed_in", about_page_with_nav(signed_in(Some(NavSection::About)))),
        (
            "search_public",
            search_page_with_nav(
                &SearchPageView {
                    dimension: "subject",
                    query_value: "github:jeffabailey/reusable-workflows-and-infrastructure",
                    viewer_did: None,
                    status: SearchStatus::Answered(&search_found),
                },
                public(Some(NavSection::Search)),
            ),
        ),
        (
            "search_signed_in",
            search_page_with_nav(
                &SearchPageView {
                    dimension: "subject",
                    query_value: "github:jeffabailey/reusable-workflows-and-infrastructure",
                    viewer_did: Some(OWNER),
                    status: SearchStatus::Answered(&search_found),
                },
                signed_in(Some(NavSection::Search)),
            ),
        ),
        (
            "philosophies_public",
            philosophies_page_with_nav(public(Some(NavSection::Philosophies))),
        ),
        (
            "philosophies_signed_in",
            philosophies_page_with_nav(signed_in(Some(NavSection::Philosophies))),
        ),
        (
            "mcp_public",
            mcp_guide_page_with_nav(None, None, public(Some(NavSection::Mcp))),
        ),
        (
            "mcp_signed_in",
            mcp_guide_page_with_nav(Some(OWNER), Some(HANDLE), signed_in(Some(NavSection::Mcp))),
        ),
        (
            "profile_public",
            profile_page_with_nav(&profile_view, public(None)),
        ),
        (
            "profile_signed_in",
            profile_page_with_nav(&profile_view, signed_in(Some(NavSection::Profile))),
        ),
        ("profile_not_found", profile_not_found_page()),
        (
            "repo_page_public",
            repo_page_with_nav(
                &RepoPageView {
                    requested: Some(LONG_REPO),
                    state: &RepoPageState::Found(Box::new(long_repo_card())),
                    claims: &long_repo_claims(),
                },
                public(None),
            ),
        ),
        (
            "repo_page_signed_in",
            repo_page_with_nav(
                &RepoPageView {
                    requested: Some(LONG_REPO),
                    state: &RepoPageState::Found(Box::new(long_repo_card())),
                    claims: &long_repo_claims(),
                },
                signed_in(None),
            ),
        ),
        (
            "repo_page_unavailable",
            repo_page_with_nav(
                &RepoPageView {
                    requested: Some(LONG_REPO),
                    state: &RepoPageState::Unavailable(ScanRefusal::GithubUnreachable),
                    claims: &long_repo_claims(),
                },
                public(None),
            ),
        ),
        (
            "repo_page_people_unavailable",
            repo_page_with_nav(
                &RepoPageView {
                    requested: Some(LONG_REPO),
                    state: &RepoPageState::Found(Box::new(RepoCard {
                        contributors: Contributors::Unavailable,
                        ..long_repo_card()
                    })),
                    claims: &RepoClaims::Unavailable,
                },
                public(None),
            ),
        ),
        ("repo_not_found", repo_not_found_page_with_nav(public(None))),
        (
            "review_queue",
            review_page(&QueueView {
                handle: HANDLE,
                csrf_token: CSRF,
                github: GithubStep::Verified {
                    login: "jeffabailey",
                },
                latest_scan: None,
                pending: std::slice::from_ref(&suggestion),
                tally: Tally::default(),
                notice: None,
            }),
        ),
        (
            "edit_suggestion",
            edit_page(&EditView {
                suggestion: &suggestion,
                csrf_token: CSRF,
                choices: &choices,
                chosen: "org.openlore.philosophy.documentation-first",
                typed_confidence: "0.25",
                guidance: None,
            }),
        ),
        (
            "repos_signed_in",
            repos_page_with_nav(
                &ReposView {
                    csrf_token: CSRF,
                    accounts: Vec::new(),
                    imports: &[],
                    chosen: 0,
                    notice: None,
                },
                signed_in(Some(NavSection::Repos)),
            ),
        ),
        (
            "github_accounts_signed_in",
            github_accounts_page_with_nav(
                OWNER,
                CSRF,
                None,
                &[],
                &[],
                false,
                signed_in(Some(NavSection::Github)),
            ),
        ),
        (
            "manual_claim_compose",
            manual_claim_compose_page_with_nav(
                &ManualClaimComposeView {
                    subject: "github:jeffabailey/reusable-workflows-and-infrastructure",
                    object: "org.openlore.philosophy.documentation-first",
                    confidence: "0.25",
                    evidence: "https://github.com/jeffabailey/reusable-workflows-and-infrastructure",
                    notice: None,
                    csrf_token: CSRF,
                },
                signed_in(Some(NavSection::NewClaim)),
            ),
        ),
        (
            "counter_compose",
            counter_compose_page(&CounterComposeView {
                target_cid: "bafyreicbrd3hjymfyqwgkfduz4tz45d75xoagphyaq53g2nokbiocjpiki",
                target_author_did: OWNER,
                target: &unsigned,
                reason: "Counter reason",
                notice: None,
                csrf_token: CSRF,
                back_path: "/@very-long-community-handle.bsky.social",
            }),
        ),
        (
            "settings_signed_in",
            settings_page_with_nav(HANDLE, OWNER, signed_in(Some(NavSection::Settings))),
        ),
        (
            "forget_me_signed_in",
            forget_me_page_with_nav(CSRF, signed_in(Some(NavSection::Settings))),
        ),
        (
            "share_preview",
            share_preview_page_listing_with_nav(
                &SharePreview {
                    plan_id: "plan-1",
                    csrf_token: CSRF,
                    text: "Check out my OpenLore claims at https://openlore.space/@very-long-community-handle.bsky.social",
                    profile_url: "https://openlore.space/@very-long-community-handle.bsky.social",
                    profile_path: "/@very-long-community-handle.bsky.social",
                    notice: None,
                },
                &[],
                signed_in(None),
            ),
        ),
        ("publish_preview", approval_preview_page(&pub_plan, CSRF)),
        ("published", published_page(AT_URI)),
        (
            "retract_preview",
            retract_preview_page(&RetractPreview {
                plan: &ret_plan,
                retracted: &unsigned,
                gate: &gate_confirming(&unsigned),
                csrf_token: CSRF,
                profile_path: "/@very-long-community-handle.bsky.social",
            }),
        ),
        ("not_found", not_found_page()),
    ]
}

#[test]
fn all_pages_include_viewport_meta_and_overflow_safe_stylesheet() {
    for (name, html) in all_rendered_pages() {
        assert!(
            html.contains(
                r#"<meta name="viewport" content="width=device-width, initial-scale=1">"#
            ),
            "WHAT: page {name} is missing the responsive viewport meta tag"
        );
        assert!(
            html.contains(r#"<link rel="stylesheet" href="/assets/app.css">"#),
            "WHAT: page {name} does not link /assets/app.css"
        );
    }

    // Structural CSS invariants that prevent horizontal scroll on narrow viewports.
    for rule in [
        "flex-wrap: wrap;",
        "overflow-x: auto;",
        "overflow-wrap: anywhere;",
        "minmax(0, 1fr)",
    ] {
        assert!(
            APP_STYLESHEET.contains(rule),
            "WHAT: app.css is missing responsive overflow guard `{rule}`"
        );
    }
}

#[test]
#[ignore = "requires headless chromium on PATH (run in local-dev)"]
fn all_pages_fit_horizontally_in_chromium_without_scrolling() {
    let widths = [320_u32, 375, 390, 768, 1280];
    let pages = all_rendered_pages();
    let dir = std::env::temp_dir().join(format!("openlore-layout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    let mut page_entries = String::new();
    for (name, html) in &pages {
        // Inline app.css and strip external scripts so srcdoc renders identically to HTTP.
        let inlined = html
            .replace(
                r#"<link rel="stylesheet" href="/assets/app.css">"#,
                &format!("<style>{APP_STYLESHEET}</style>"),
            )
            .replace(r#"<script src="/assets/htmx.js" defer></script>"#, "")
            .replace(r#"<script src="/assets/handle.js"></script>"#, "")
            .replace(r#"<script src="/assets/search.js"></script>"#, "");
        // Escape `</script` so it cannot terminate the outer script tag.
        let escaped = serde_json::to_string(&inlined)
            .expect("json string")
            .replace("</", "<\\/");
        page_entries.push_str(&format!("{{name:{name:?},html:{escaped}}},\n"));
    }
    let widths_js = format!("{widths:?}");
    let harness = format!(
        r#"<!DOCTYPE html><html><body>
<iframe id="f" style="border:0;height:900px"></iframe>
<pre id="out">PENDING</pre>
<script>
const pages = [{page_entries}];
const widths = {widths_js};
const iframe = document.getElementById('f');
const results = [];
let idx = 0;
function nextPage() {{
  if (idx >= pages.length) {{
    document.getElementById('out').textContent = results.length ? results.join('\n') : 'ALL_OK';
    return;
  }}
  const p = pages[idx++];
  iframe.onload = () => {{
    const cw = iframe.contentWindow;
    const doc = cw.document;
    for (const w of widths) {{
      iframe.style.width = w + 'px';
      // Force synchronous layout flush after resizing the iframe.
      void doc.documentElement.offsetWidth;
      const sw = doc.documentElement.scrollWidth;
      const iw = cw.innerWidth;
      if (sw > iw) {{
        const offenders = [];
        for (const el of doc.querySelectorAll('*')) {{
          const rect = el.getBoundingClientRect();
          if (rect.right > iw + 0.5) {{
            const tag = el.tagName.toLowerCase()
              + (el.className && typeof el.className === 'string' ? '.' + el.className.trim().replace(/\s+/g, '.') : '');
            offenders.push(tag + '(' + Math.round(rect.right) + '>' + iw + ')');
          }}
        }}
        results.push(p.name + '@' + w + 'px: scrollWidth=' + sw + ' > innerWidth=' + iw + ' offenders=' + offenders.slice(0, 6).join(', '));
      }}
    }}
    nextPage();
  }};
  iframe.srcdoc = p.html;
}}
nextPage();
</script></body></html>"#
    );
    let harness_path = dir.join("harness.html");
    std::fs::write(&harness_path, harness).expect("write harness");

    let output = Command::new("chromium")
        .args([
            "--headless",
            "--no-sandbox",
            "--disable-gpu",
            "--window-size=1400,1000",
            "--virtual-time-budget=10000",
            "--dump-dom",
        ])
        .arg(format!("file://{}", harness_path.display()))
        .output()
        .expect("run chromium");

    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "chromium failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let dom = String::from_utf8_lossy(&output.stdout);
    let start = dom
        .find(r#"<pre id="out">"#)
        .expect("harness output missing")
        + r#"<pre id="out">"#.len();
    let end = dom[start..].find("</pre>").expect("closing </pre>") + start;
    let report = dom[start..end].trim();
    assert_eq!(
        report, "ALL_OK",
        "WHAT: one or more pages overflow horizontally:\n{report}"
    );
}

/// ADR-016 D3: what the gate says when GitHub just called every repo this
/// record names public — the answer these page contracts assume.
fn gate_confirming(
    claim: &ports::claim_domain::UnsignedClaim,
) -> review_domain::public_repo::PublicRepoAnswer {
    let public = review_domain::public_repo::claim_record_repos(claim)
        .names()
        .map(|name| {
            let full_name = name.full_name();
            (
                name.clone(),
                ports::PublicRepo {
                    repo_id: 1,
                    full_name,
                },
            )
        })
        .collect();
    review_domain::public_repo::PublicRepoAnswer::of(public)
}
