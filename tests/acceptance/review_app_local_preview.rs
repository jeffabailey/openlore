//! fix-review-app-repos-link 01-02 — a dev-only local preview of the review
//! app on the fake Bluesky / PDS / GitHub network.
//!
//! `launch_local_preview` is `#[ignore]`d: `./review-app-preview.sh` runs it
//! with `--ignored --nocapture`. It starts the hermetic world (fake ATProto
//! directory + PDS that is also the OAuth server and approves on its own,
//! fake GitHub, a fake claim index, the DEBUG review app on 127.0.0.1 with the development-only
//! `REVIEW_APP_ALLOW_LOOPBACK_HTTP=1`), prints what to do, and blocks until
//! Ctrl-C or stdin EOF. Nothing reaches the network beyond loopback.
//!
//! The sign-in link: the app's CSP (`form-action 'self' https:`) governs
//! where a form submission may be redirected, so a real browser refuses the
//! "Sign in with Bluesky" form's 303 to the fake PDS (plain HTTP, another
//! port). The preview does not touch that header. Instead it serves a sign-in
//! link on another loopback port: it posts the handle to the app's `/signin`
//! itself and sends the browser on to the PDS with a plain 303, which a GET
//! navigation may follow. The session cookie the app sets on its callback is
//! the production one (`__Host-`, Secure, HttpOnly).
//!
//! The non-ignored smoke test builds the SAME world through the SAME
//! [`local_preview`] function and walks the printed instructions with the
//! harness browser, so it proves the launcher's world.

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use openlore_test_support::fake_github_accounts::SocialAccountEntry;
use openlore_test_support::{ContributorList, ContributorRow, GithubRepo, RepoDisplay};
use review_app::claim_index::{FakeIndex, IndexedRow};
use review_app::repos_and_accounts::*;
use review_app::*;

/// The running preview and the persona its banner tells a person to use.
struct LocalPreview {
    world: ReviewWorld,
    persona: Persona,
    sign_in_link_origin: String,
}

impl LocalPreview {
    fn origin(&self) -> &str {
        self.world.app.origin()
    }

    fn sign_in_handle(&self) -> &'static str {
        self.persona.handle()
    }

    fn github_login(&self) -> &'static str {
        self.persona.github_login()
    }

    /// Opening this signs `handle` in (the fake PDS approves at once).
    fn sign_in_link(&self, handle: &str) -> String {
        format!("{}/?handle={handle}", self.sign_in_link_origin)
    }
}

/// Seed realistic published claims and rich public GitHub profile data
/// (bio, name, company, location, website, social links, orgs) for every
/// fixture persona so opening any `/@<handle>` profile in the local preview
/// showcases both claims and the live GitHub card:
/// - Priya & Dmitri: owner-verified claims + full live GitHub profile card.
/// - Aisha & Sam: third-party (`unverified-by-owner`) claims, no leaked card.
///
/// Every claim is also in the fake claim index, so search and the public repo
/// pages show it, as they do once the real index has read a published claim.
fn seed_preview_claims(world: &ReviewWorld, index: &FakeIndex) {
    // Rich public GitHub profile metadata for Priya (bio already holds her DID).
    world.github.set_bio(
        Persona::Priya.github_login(),
        Some(&format!(
            "Rust systems & local-first tools · {}",
            Persona::Priya.did()
        )),
    );
    world.github.set_profile_details(
        Persona::Priya.github_login(),
        Some("Priya Raman"),
        Some("Tidepool Systems"),
        Some("Portland, OR"),
        Some("https://priyaraman.dev"),
        Some("https://avatars.githubusercontent.com/u/5310001"),
    );
    world.github.set_social_accounts(
        Persona::Priya.github_login(),
        vec![
            SocialAccountEntry::bluesky("https://bsky.app/profile/priyaraman.bsky.social"),
            SocialAccountEntry::of("mastodon", "https://hachyderm.io/@priyaraman"),
        ],
    );
    world.github.set_orgs(
        Persona::Priya.github_login(),
        vec!["tidepool-rs", "openlore-community"],
    );

    // Rich public GitHub profile metadata for Dmitri (verified bio + orgs + social).
    world.github.set_bio(
        Persona::Dmitri.github_login(),
        Some(&format!(
            "Deterministic builds & storage engines · {}",
            Persona::Dmitri.did()
        )),
    );
    world.github.set_profile_details(
        Persona::Dmitri.github_login(),
        Some("Dmitri Volkov"),
        Some("Volkov Labs"),
        Some("Berlin, DE"),
        Some("https://volkov.dev"),
        Some("https://avatars.githubusercontent.com/u/5310002"),
    );
    world.github.set_social_accounts(
        Persona::Dmitri.github_login(),
        vec![SocialAccountEntry::bluesky(
            "https://bsky.app/profile/dmitri.volkov.dev",
        )],
    );
    world
        .github
        .set_orgs(Persona::Dmitri.github_login(), vec!["ferrite-systems"]);

    let fixtures: &[(Persona, Suggestion, i64)] = &[
        (Persona::Priya, priya::TIDEPOOL_MEMORY_SAFETY, 8_500),
        (Persona::Priya, priya::TIDEPOOL_TEST_DRIVEN, 7_500),
        (Persona::Priya, priya::QUILL_DOCS_DOCUMENTATION_FIRST, 8_000),
        (
            Persona::Dmitri,
            Suggestion::new("dvolkov", "forge-01", Philosophy::DependencyPinning),
            8_000,
        ),
        (
            Persona::Dmitri,
            Suggestion::new("dvolkov", "forge-01", Philosophy::MemorySafety),
            9_000,
        ),
        (Persona::Aisha, priya::QUILL_DOCS_DOCUMENTATION_FIRST, 7_000),
        (
            Persona::Aisha,
            Suggestion::new("dvolkov", "forge-01", Philosophy::SemanticVersioning),
            6_500,
        ),
        (Persona::Sam, priya::TIDEPOOL_DEPENDENCY_PINNING, 5_000),
    ];

    for (persona, suggestion, confidence_bp) in fixtures {
        let claim = self_attested_claim_value(persona.did(), *suggestion, *confidence_bp, &[]);
        let cid = seed_claim_record(&world.atproto, persona.did(), claim, None);
        index.publish(
            IndexedRow::by(
                *persona,
                &cid,
                &suggestion.subject(),
                suggestion.philosophy.slug(),
            )
            .confidence(*confidence_bp as f64 / 10_000.0),
        );
    }
}

/// The public repo pages worth opening: what each one shows, and its repo.
const REPO_PAGES: [(&str, &str); 5] = [
    (
        "details, inferences, people and claims",
        "priyaraman/tidepool",
    ),
    (
        "claims, and a contributor list GitHub will not serve",
        "priyaraman/quill-docs",
    ),
    ("no claims and no contributors", "priyaraman/sandbar"),
    ("nothing inferred: a bare repo", "priyaraman/blank-slate"),
    ("no such repo", "priyaraman/no-such-repo"),
];

/// Give the preview's repos what a public repo page shows: a description, a
/// website, topics, contributors, and a claim nothing on GitHub hints at.
fn seed_preview_repo_pages(world: &ReviewWorld, index: &FakeIndex) {
    let priya = Persona::Priya.github_login();
    world.github.describe_repo(
        priya,
        "tidepool",
        RepoDisplay {
            description: Some("Local-first tide and current models for small harbors".into()),
            homepage: Some("https://tidepool.example/docs".into()),
            topics: ["rust", "oceanography", "simulation", "local-first"]
                .map(String::from)
                .to_vec(),
            license: Some("MIT".into()),
            forks: 37,
            private: false,
        },
        ContributorList::Rows(vec![
            ContributorRow::user(priya, 5_310_001, 1_284),
            ContributorRow::user(Persona::Dmitri.github_login(), 5_310_002, 96),
            ContributorRow::user("harbor-master", 5_310_010, 41),
            ContributorRow::user("mlindqvist", 5_310_011, 1),
            ContributorRow::bot("dependabot[bot]", 5_310_012, 212),
        ]),
    );
    world.github.describe_repo(
        priya,
        "quill-docs",
        RepoDisplay {
            description: Some("Docs that read well in a terminal".into()),
            ..RepoDisplay::default()
        },
        ContributorList::TooLarge,
    );
    world.github.describe_repo(
        priya,
        "sandbar",
        RepoDisplay::default(),
        ContributorList::Rows(Vec::new()),
    );
    world
        .github
        .put_repo(priya, GithubRepo::owned("blank-slate"));
    index.publish(
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreipreviewreproduciblebuilds",
            "github:priyaraman/tidepool",
            "reproducible-builds",
        )
        .app_signed(),
    );
}

/// The one setup the launcher and its smoke test share: the
/// review-app-repos-and-accounts world (Priya owns 7 public repos and her
/// fake GitHub bio already carries her DID, so Verify succeeds at once),
/// pre-seeded claims on every fixture persona's PDS and in the claim index,
/// public repo pages to open, and the sign-in link.
fn local_preview() -> LocalPreview {
    let index = FakeIndex::start(Vec::new());
    let index_url = index.url.clone();
    let world = rra_world_with_settings(|settings| {
        settings
            .extra_env
            .push(("OPENLORE_INDEXER_URL".to_string(), index_url));
    });
    seed_preview_claims(&world, &index);
    seed_preview_repo_pages(&world, &index);
    let sign_in_link_origin = serve_sign_in_link(world.app.origin());
    LocalPreview {
        world,
        persona: Persona::Priya,
        sign_in_link_origin,
    }
}

/// What the launcher prints: where to go and what to type.
fn banner(preview: &LocalPreview) -> String {
    let others = Persona::ALL
        .iter()
        .filter(|p| **p != preview.persona)
        .map(|p| preview.sign_in_link(p.handle()))
        .collect::<Vec<_>>();
    let mut lines = vec![
        String::new(),
        "OpenLore review app: local preview (fake Bluesky, PDS and GitHub on loopback)".into(),
        String::new(),
        format!("  App        {}", preview.origin()),
        format!(
            "  1. Sign in  open {}",
            preview.sign_in_link(preview.sign_in_handle())
        ),
        format!(
            "              (signs in {} at the fake PDS: no password, no consent screen;",
            preview.sign_in_handle()
        ),
        "               the app's own \"Sign in with Bluesky\" form is refused by its CSP".into(),
        "               on plain-HTTP loopback, so use this link)".into(),
        format!(
            "  2. GitHub   follow \"Verify GitHub ownership\", enter {}, press \"Verify\"",
            preview.github_login()
        ),
        format!(
            "              (the fake github.com/{} bio already carries {})",
            preview.github_login(),
            preview.persona.did()
        ),
        "  3. Then     press \"Scan my repos\", or follow \"Choose repos\" in the footer".into(),
        String::new(),
        "  Other fixture personas:".into(),
    ];
    lines.extend(others.into_iter().map(|link| format!("    {link}")));
    lines.push(String::new());
    lines.push("  Public profiles (pre-seeded with claims):".into());
    lines.extend(
        Persona::ALL
            .iter()
            .map(|p| format!("    {}/@{}", preview.origin(), p.handle())),
    );
    lines.push(String::new());
    lines.push("  Public repo pages (only the fake GitHub's repos exist here):".into());
    for (shows, repo) in REPO_PAGES {
        lines.push(format!("    {}/repo/{repo}", preview.origin()));
        lines.push(format!("      {shows}"));
    }
    lines.push(String::new());
    lines.push(
        "  Ways in to a repo page: \"Repos owned\" on Priya's profile, or this search:".into(),
    );
    lines.push(format!(
        "    {}/search?object=memory-safety",
        preview.origin()
    ));
    lines.push(String::new());
    lines.push("Press Ctrl-C (or close stdin) to stop the app and every fake server.".into());
    lines.join("\n")
}

/// How long the sign-in link waits on the browser or the app.
const SIGN_IN_LINK_TIMEOUT: Duration = Duration::from_secs(5);

/// Serve the sign-in link on a free loopback port; returns its origin. Each
/// connection gets its own thread, so a stalled one cannot block the next.
fn serve_sign_in_link(app_origin: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the sign-in link");
    let origin = format!(
        "http://{}",
        listener.local_addr().expect("sign-in link address")
    );
    let app_origin = app_origin.to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let app_origin = app_origin.clone();
            std::thread::spawn(move || answer_sign_in_link(stream, &app_origin));
        }
    });
    origin
}

/// One request: post `?handle=` to the app's `/signin` as its own form would,
/// then send the browser on to wherever the app sent it (the PDS's authorize).
fn answer_sign_in_link(mut stream: TcpStream, app_origin: &str) {
    let _ = stream.set_read_timeout(Some(SIGN_IN_LINK_TIMEOUT));
    let mut request_line = String::new();
    let _ = BufReader::new(&stream).read_line(&mut request_line);
    let reply = match handle_param(&request_line) {
        Some(handle) => match app_sign_in_redirect(app_origin, &handle) {
            Some(location) => format!(
                "HTTP/1.1 303 See Other\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
            None => plain_reply("502 Bad Gateway", "the review app did not start a sign-in"),
        },
        None => plain_reply("404 Not Found", "open /?handle=<a fixture handle>"),
    };
    let _ = stream.write_all(reply.as_bytes());
}

fn plain_reply(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// `GET /?handle=X HTTP/1.1` → `X` (fixture handles need no decoding).
fn handle_param(request_line: &str) -> Option<String> {
    let target = request_line.split_whitespace().nth(1)?;
    let query = target.split_once('?')?.1;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("handle="))
        .filter(|handle| !handle.is_empty())
        .map(str::to_string)
}

/// The app's answer to its own sign-in form: the `Location` of its 303.
fn app_sign_in_redirect(app_origin: &str, handle: &str) -> Option<String> {
    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(SIGN_IN_LINK_TIMEOUT)
        .build()
        .ok()?;
    let response = client
        .post(format!("{app_origin}/signin"))
        .header("origin", app_origin)
        .form(&[("handle", handle)])
        .send()
        .ok()?;
    let location = response.headers().get("location")?.to_str().ok()?;
    Some(location.to_string())
}

/// Blocks until stdin reaches EOF (Ctrl-C ends the whole process group).
fn wait_for_stdin_eof() {
    let mut sink = std::io::sink();
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut sink);
}

/// @driving_port @real-io
/// Scenario: local preview signs in a fixture persona on loopback and reaches Choose repos
///   Given the local preview is running and has printed its banner
///   When a person opens the printed sign-in link
///   And verifies GitHub with the printed login
///   Then they land on their review queue
///   When they press "Choose repos"
///   Then they see the Choose repos page
///   And a scan of their repos completes
#[test]
fn local_preview_signs_in_a_fixture_persona_on_loopback_and_reaches_choose_repos() {
    let preview = local_preview();
    let printed = banner(&preview);
    let sign_in_link = preview.sign_in_link(preview.sign_in_handle());
    assert!(preview.origin().starts_with("http://127.0.0.1:"));
    // Formatting checks only: the banner is built from these same values.
    // The browser walk below is what proves the printed steps work.
    assert!(printed.contains(preview.origin()), "{printed}");
    assert!(printed.contains(&sign_in_link), "{printed}");
    assert!(printed.contains(preview.github_login()), "{printed}");

    let mut browser = Browser::new(preview.origin());
    let signed_in = browser.open(&sign_in_link).clone();
    assert!(
        signed_in.url.starts_with(preview.origin()),
        "{}",
        signed_in.url
    );
    then_sees_signed_in_as(&signed_in, preview.persona);
    let verified = when_verifies_github(&mut browser, preview.github_login()).clone();
    then_sees_verified(&verified, preview.persona);

    let queue = browser.open("/review").clone();
    assert!(queue.shows("Your suggestions"), "{}", queue.text());
    let repos = browser.press("Choose repos").clone();
    assert!(repos.url.ends_with("/repos"), "{}", repos.url);
    assert!(
        repos.html.contains("<h1>Choose repos</h1>"),
        "{}",
        repos.text()
    );

    assert_eq!(
        when_scan_finishes(&mut browser),
        "completed",
        "{}",
        browser.page.text()
    );
}

/// @driving_port @real-io
/// Scenario: every fixture persona in the local preview has pre-seeded claims
///   Given the local preview is running
///   When a reader opens /@<handle> for Priya, Dmitri, Aisha, and Sam
///   Then every profile returns HTTP 200 with published claims visible
///   And Priya and Dmitri show owner-verified claims and a live GitHub card
///   And Aisha and Sam show unverified-by-owner claims with no GitHub card
#[test]
fn local_preview_seeds_published_claims_for_every_fixture_persona() {
    let preview = local_preview();
    let mut reader = Browser::new(preview.origin());

    for (persona, expected_slug, expect_verified_card) in [
        (Persona::Priya, "memory-safety", true),
        (Persona::Dmitri, "dependency-pinning", true),
        (Persona::Aisha, "documentation-first", false),
        (Persona::Sam, "dependency-pinning", false),
    ] {
        let page = reader.open(&format!("/@{}", persona.handle())).clone();
        assert_eq!(page.status, 200, "profile for {}", persona.handle());
        assert!(
            page.shows(expected_slug),
            "expected seeded claim {expected_slug} on /@{};\n{}",
            persona.handle(),
            page.text()
        );
        assert_eq!(
            page.html.contains(r#"class="github-profile-card""#),
            expect_verified_card,
            "unexpected github-profile-card state on /@{};\n{}",
            persona.handle(),
            page.html
        );
    }

    // Verify rich GitHub profile data (name, company, location, website, social, orgs)
    // renders live on Priya's and Dmitri's verified profile cards.
    let priya_page = reader
        .open(&format!("/@{}", Persona::Priya.handle()))
        .clone();
    for expected in [
        "Priya Raman",
        "Tidepool Systems",
        "Portland, OR",
        "https://priyaraman.dev",
        "https://bsky.app/profile/priyaraman.bsky.social",
        "https://hachyderm.io/@priyaraman",
        "tidepool-rs",
        "openlore-community",
    ] {
        assert!(
            priya_page.shows(expected),
            "expected GitHub profile detail {expected:?} on Priya's profile;\n{}",
            priya_page.text()
        );
    }

    let dmitri_page = reader
        .open(&format!("/@{}", Persona::Dmitri.handle()))
        .clone();
    for expected in [
        "Dmitri Volkov",
        "Volkov Labs",
        "Berlin, DE",
        "https://volkov.dev",
        "https://bsky.app/profile/dmitri.volkov.dev",
        "ferrite-systems",
    ] {
        assert!(
            dmitri_page.shows(expected),
            "expected GitHub profile detail {expected:?} on Dmitri's profile;\n{}",
            dmitri_page.text()
        );
    }
}

/// @driving_port @real-io
/// Scenario: the local preview shows the public repo page in each of its states
///   Given the local preview is running and has printed its banner
///   When a signed-out reader opens each printed repo page
///   Then tidepool shows its details, inferences, people and claims
///   And the other pages show the state the banner names
///   And the profile and the printed search both lead to tidepool's page
#[test]
fn local_preview_shows_the_public_repo_page_and_the_ways_in() {
    let preview = local_preview();
    let printed = banner(&preview);
    let mut reader = Browser::new(preview.origin());

    for (repo, status, shown) in [
        (
            "priyaraman/tidepool",
            200,
            &[
                "Local-first tide and current models for small harbors",
                "https://tidepool.example/docs",
                "oceanography",
                "MIT",
                "Inferred from public signals",
                "1284 commits",
                "dvolkov",
                "reproducible-builds",
            ][..],
        ),
        (
            "priyaraman/quill-docs",
            200,
            &[
                "GitHub does not list contributors for this repo",
                "documentation-first",
            ][..],
        ),
        (
            "priyaraman/sandbar",
            200,
            &[
                "No contributors to show",
                "No published claims about this repo",
            ][..],
        ),
        (
            "priyaraman/blank-slate",
            200,
            &["No philosophies inferred from public signals"][..],
        ),
        ("priyaraman/no-such-repo", 404, &["Repo not found"][..]),
    ] {
        let address = format!("{}/repo/{repo}", preview.origin());
        assert!(printed.contains(&address), "{printed}");
        let page = reader.open(&address).clone();
        assert_eq!(page.status, status, "{repo}:\n{}", page.text());
        for phrase in shown {
            assert!(
                page.shows(phrase),
                "{repo} must show {phrase:?}:\n{}",
                page.text()
            );
        }
    }
    let printed_pages = printed.matches("/repo/").count();
    assert_eq!(printed_pages, REPO_PAGES.len(), "{printed}");

    let search = format!("{}/search?object=memory-safety", preview.origin());
    assert!(printed.contains(&search), "{printed}");
    let profile = format!("/@{}", Persona::Priya.handle());
    for way_in in [profile, search] {
        let page = reader.open(&way_in).clone();
        assert!(
            html::links(&page.html)
                .iter()
                .any(|(_, href)| href == "/repo/priyaraman/tidepool"),
            "{way_in} must lead to tidepool's page:\n{}",
            page.text()
        );
    }
}

/// The launcher. Run it through `./review-app-preview.sh`.
#[test]
#[ignore = "dev-only launcher: ./review-app-preview.sh"]
fn launch_local_preview() {
    let preview = local_preview();
    println!("{}", banner(&preview));
    wait_for_stdin_eof();
    println!("Stopping the review app and the fake servers.");
    drop(preview);
}
