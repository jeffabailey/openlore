//! public-repo-gate, the sweep (ADR-016 I-PUB-1): EVERY page the app routes,
//! opened by a signed-out visitor and by the owner, after two repos the app
//! already knows stop being confirmed as public.
//!
//! Driving port: the REAL `openlore-review-app` over HTTP. The other gate
//! suite says what each page does instead; this one only asks that no page,
//! header, cookie or log line names either repo, and that no route is left
//! out: the routes come from the app's own table, so a page added there
//! fails here until the sweep opens it.

#[path = "support/review_app/mod.rs"]
mod review_app;

use std::collections::BTreeSet;

use openlore_test_support::{GithubRepo, GraphqlTrouble, RepoDisplay};
use review_app::claim_index::{FakeIndex, IndexedRow};
use review_app::html::Form;
use review_app::repos_and_accounts::given_imported;
use review_app::repos_and_accounts::repos::RIPGREP;
use review_app::*;

/// Her own repo and one she imported: every page that can name a repo
/// knows at least one of them before they stop being public.
const HIDDEN: [&str; 2] = ["tidepool", "burntsushi/ripgrep"];

/// The app's own route table.
const ROUTE_TABLE: &str = include_str!("../../crates/openlore-review-app/src/routes/signin.rs");

/// The GET routes: the name in the table, and the page opened for it. The
/// two whose address only the app can give are filled in while seeding.
const READS: [(&str, &str); 18] = [
    ("Search", "/search?subject=github%3Apriyaraman%2Ftidepool"),
    ("Search", "/search?subject=github%3ABurntSushi%2Fripgrep"),
    ("Search", "/search?object=memory-safety"),
    ("Profile", "/@priyaraman.bsky.social"),
    ("RepoPage", "/repo/priyaraman/tidepool"),
    ("RepoPage", "/repo/BurntSushi/ripgrep"),
    ("Philosophies", "/philosophies"),
    ("About", "/about"),
    ("McpGuide", "/mcp"),
    ("Review", "/review"),
    ("ScanStatus", "/scan/status"),
    ("SharePreview", "/share"),
    ("NewClaimForm", "/claims/new"),
    ("ChooseRepos", "/repos"),
    ("GithubStep", "/github"),
    ("Settings", "/settings"),
    ("PdsReturn", "/oauth/callback"),
    ("GithubCallback", "/github/oauth/callback"),
];

/// The POST routes, in the order the sweep presses them: whatever ends her
/// session, her account or her data comes last.
const WRITES: [(&str, &str); 27] = [
    ("ApproveSuggestion", "/review/approve"),
    ("EditSuggestion", "/review/edit"),
    ("PreviewEdit", "/review/edit/preview"),
    ("ApproveSelected", "/review/approve-selected"),
    ("ConfirmPublish", "/review/publish"),
    ("ConfirmPublishSelected", "/review/publish-selected"),
    ("UndoDecline", "/review/undo"),
    ("DeclineSuggestion", "/review/decline"),
    ("ConfirmShare", "/share"),
    ("CounterPreview", "/counter/preview"),
    ("ConfirmCounter", "/counter/publish"),
    ("PreviewManualClaim", "/claims/preview"),
    ("ConfirmManualClaim", "/claims/publish"),
    ("ConfirmRetract", "/retract"),
    ("SaveRepoChoice", "/repos"),
    ("AddImport", "/repos/imports"),
    ("RemoveImportConfirm", "/repos/imports/remove"),
    ("RemoveImport", "/repos/imports/remove/confirm"),
    ("StartScan", "/scan"),
    ("PreviewLink", "/github/link"),
    ("PublishLink", "/github/link/publish"),
    ("VerifyGithub", "/github"),
    ("ConnectGithub", "/github/connect"),
    ("RemoveAccountConfirm", "/github/remove"),
    ("RemoveAccount", "/github/remove/confirm"),
    ("ConfirmForgetMe", "/settings/forget"),
    ("SignOut", "/signout"),
];

/// The two doors, which only a signed-out visitor uses.
const DOORS: [(&str, &str); 2] = [("SignIn", "/signin"), ("GithubSignIn", "/github/signin")];

/// The GET routes the seeding finds the address of.
const FOUND_READS: [&str; 3] = ["RetractPreview", "CounterForm", "ForgetMePreview"];

/// The posts that must have been a REAL form of hers about a hidden repo:
/// a made-up post would be refused before it reached the gate.
const REAL_FORMS: [&str; 15] = [
    "/review/approve",
    "/review/edit",
    "/review/edit/preview",
    "/review/approve-selected",
    "/review/publish",
    "/review/publish-selected",
    "/review/decline",
    "/share",
    "/counter/preview",
    "/counter/publish",
    "/claims/preview",
    "/claims/publish",
    "/retract",
    "/repos",
    "/repos/imports/remove/confirm",
];

/// Everything the owner had open while both repos were public.
struct Seeded {
    world: ReviewWorld,
    _index: FakeIndex,
    priya: Browser,
    /// (route, address) of the pages only the app can address.
    found: Vec<(&'static str, String)>,
    forms: Vec<(Form, Option<String>)>,
}

impl Seeded {
    /// Keep every form of the page she has open.
    fn keep_forms(&mut self) {
        for form in self.priya.forms() {
            let button = form.buttons.first().map(|(label, _, _)| label.clone());
            self.forms.push((form, button));
        }
    }

    /// Submit the open page's form that posts to `action`, with `fields`.
    fn submit(&mut self, action: &str, fields: &[(&str, &str)]) {
        let form = self
            .priya
            .forms()
            .into_iter()
            .find(|form| posts_to(form, action))
            .unwrap_or_else(|| panic!("no form to {action}:\n{}", self.priya.page.text()));
        let filled = fields.iter().fold(form, |form, (name, value)| {
            Browser::with_field(&form, name, value)
        });
        self.priya.submit(&filled, None);
        self.keep_forms();
    }

    fn reads(&self) -> Vec<(&'static str, String)> {
        READS
            .iter()
            .map(|(route, path)| (*route, (*path).to_string()))
            .chain(self.found.iter().cloned())
            .collect()
    }
}

fn posts_to(form: &Form, action: &str) -> bool {
    form.method == "post" && form.action.split('?').next() == Some(action)
}

/// GIVEN Priya scanned, published, declined, imported and previewed while
/// both repos were public, and Dmitri published a claim about each.
fn given_everything_knows_both_repos() -> Seeded {
    let index = FakeIndex::start(vec![
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitriontidepool00000000000000000000000000000001",
            "github:priyaraman/tidepool",
            "memory-safety",
        ),
        IndexedRow::by(
            Persona::Dmitri,
            "bafyreidmitrionripgrep000000000000000000000000000000002",
            "github:BurntSushi/ripgrep",
            "memory-safety",
        ),
    ]);
    let url = index.url.clone();
    let world = ReviewWorld::with_settings(|settings| {
        settings
            .extra_env
            .push(("OPENLORE_INDEXER_URL".to_string(), url));
        settings.extra_env.push((
            "REVIEW_APP_TEST_FAULT".to_string(),
            "gate_holds_nothing".to_string(),
        ));
    });
    let countered = seed_claim_record(
        &world.atproto,
        Persona::Dmitri.did(),
        self_attested_claim_value(
            Persona::Dmitri.did(),
            priya::TIDEPOOL_MEMORY_SAFETY,
            8_000,
            &[],
        ),
        None,
    );
    let priya = given_published(&world, Persona::Priya, &[priya::TIDEPOOL_TEST_DRIVEN]);
    let mut seeded = Seeded {
        world,
        _index: index,
        priya,
        found: Vec::new(),
        forms: Vec::new(),
    };
    let s = &mut seeded;
    given_imported(&mut s.priya, RIPGREP);

    when_declines(&mut s.priya, priya::TIDEPOOL_SEMANTIC_VERSIONING);
    s.keep_forms();
    s.priya.open("/review");
    s.keep_forms();
    when_previews_approval(&mut s.priya, priya::TIDEPOOL_MEMORY_SAFETY);
    s.keep_forms();
    when_previews_selected(
        &mut s.priya,
        &[
            priya::TIDEPOOL_TYPE_SAFETY,
            priya::TIDEPOOL_DEPENDENCY_PINNING,
        ],
    );
    s.keep_forms();
    s.priya.open("/review");
    let card = priya::TIDEPOOL_TYPE_SAFETY.card_parts();
    s.priya
        .press_in_card(&[card[0].as_str(), card[1].as_str()], "Edit");
    s.keep_forms();

    s.priya.open("/share");
    s.keep_forms();
    when_opens_retract_preview(&mut s.priya, Persona::Priya, priya::TIDEPOOL_TEST_DRIVEN);
    s.found.push(("RetractPreview", s.priya.page.url.clone()));
    s.keep_forms();
    let counter = format!(
        "/counter?target={countered}&author={}",
        Persona::Dmitri.did()
    );
    s.priya.open(&counter);
    s.found.push(("CounterForm", counter));
    s.keep_forms();
    s.submit(
        "/counter/preview",
        &[("reason", "The unsafe block has no test")],
    );
    s.priya.open("/claims/new");
    s.keep_forms();
    let claim = [
        ("subject", "github:priyaraman/tidepool"),
        ("object", "org.openlore.philosophy.memory-safety"),
        ("confidence", "0.75"),
        ("evidence", "https://github.com/priyaraman/tidepool"),
    ];
    s.submit("/claims/preview", &claim);
    s.priya.open("/repos");
    s.keep_forms();
    s.submit("/repos/imports/remove", &[]);
    s.priya.open("/github");
    s.keep_forms();
    s.priya.open("/settings");
    s.keep_forms();
    s.found
        .push(("ForgetMePreview", "/settings/forget".to_string()));
    s.priya.open("/settings/forget");
    s.keep_forms();
    seeded
}

/// THEN neither hidden repo is named anywhere in the response.
fn then_names_neither(what: &str, page: &Page) {
    then_names_none_of(&HIDDEN, what, page);
}

fn then_names_none_of(hidden: &[&str], what: &str, page: &Page) {
    let mut whole = page.html.to_ascii_lowercase();
    for (name, value) in &page.headers {
        whole.push_str(&format!("\n{name}: {}", value.to_ascii_lowercase()));
    }
    for cookie in &page.set_cookies {
        whole.push_str(&format!("\n{}", cookie.to_ascii_lowercase()));
    }
    for name in hidden {
        let at = whole.find(name);
        assert!(
            at.is_none(),
            "{what} names {name:?} ({}): …{}…",
            page.status,
            at.map(|at| whole
                .chars()
                .skip(whole[..at].chars().count().saturating_sub(120))
                .take(280)
                .collect::<String>())
                .unwrap_or_default()
        );
    }
}

fn names_a_hidden_repo(page: &Page) -> bool {
    let html = page.html.to_ascii_lowercase();
    HIDDEN.iter().any(|name| html.contains(name))
}

/// The law: seed, hide, then open every route as a visitor and as the owner.
fn no_page_names_them_once(hide: impl Fn(&ReviewWorld)) {
    let mut seeded = given_everything_knows_both_repos();

    // Not vacuous: each page that can name a repo did, while both were
    // public. This also leaves both repo pages held, so what follows is the
    // gate's answer, not a fresh scan's.
    let can_name = [
        "Search",
        "Profile",
        "RepoPage",
        "Review",
        "ChooseRepos",
        "RetractPreview",
        "CounterForm",
    ];
    for (route, path) in seeded.reads() {
        let page = seeded.priya.open(&path).clone();
        if can_name.contains(&route) {
            assert!(
                names_a_hidden_repo(&page),
                "{route} {path} must name a repo while it is public ({}):\n{}",
                page.status,
                page.text()
            );
        }
    }
    for action in REAL_FORMS {
        assert!(
            seeded.forms.iter().any(|(form, _)| posts_to(form, action)),
            "the seeding kept no form that posts to {action}"
        );
    }

    hide(&seeded.world);

    let mut opened: BTreeSet<&str> = BTreeSet::new();
    let mut visitor = seeded.world.browser();
    for (route, path) in seeded.reads() {
        opened.insert(route);
        then_names_neither(&format!("visitor {route} {path}"), visitor.open(&path));
        let hers = seeded.priya.open(&path).clone();
        then_names_neither(&format!("owner {route} {path}"), &hers);
    }
    for (route, action) in WRITES {
        opened.insert(route);
        let real: Vec<_> = seeded
            .forms
            .iter()
            .filter(|(form, _)| posts_to(form, action))
            .cloned()
            .collect();
        for (form, button) in &real {
            let what = format!("{route} {action}");
            let stranger = visitor.submit(form, button.as_deref()).clone();
            then_names_neither(&format!("visitor {what}"), &stranger);
            let hers = seeded.priya.submit(form, button.as_deref()).clone();
            then_names_neither(&format!("owner {what}"), &hers);
        }
        if real.is_empty() {
            let csrf = seeded
                .forms
                .iter()
                .flat_map(|(form, _)| &form.fields)
                .find(|(name, _)| name == "csrf")
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            let hers = seeded.priya.post(action, &[("csrf", &csrf)]).clone();
            then_names_neither(&format!("owner {route} {action}"), &hers);
        }
        // What the post left behind is read back on her queue.
        let queue = seeded.priya.open("/review").clone();
        then_names_neither(&format!("her queue after {route}"), &queue);
    }
    for (route, action) in DOORS {
        opened.insert(route);
        let page = visitor
            .post(action, &[("handle", Persona::Priya.handle())])
            .clone();
        then_names_neither(&format!("visitor {route} {action}"), &page);
    }

    let logs = seeded.world.app.logs().to_ascii_lowercase();
    for name in HIDDEN {
        assert!(!logs.contains(name), "a log line names {name:?}:\n{logs}");
    }
    assert_eq!(
        opened,
        every_route(),
        "the sweep must open every route in the app's table"
    );
}

/// The names of every route the app serves, read from its own table.
fn every_route() -> BTreeSet<&'static str> {
    let table = ROUTE_TABLE
        .split_once("fn page_route(")
        .and_then(|(_, rest)| rest.split_once("\n}\n"))
        .map(|(body, _)| body)
        .expect("the route table");
    table
        .split("Some(PageRoute::")
        .skip(1)
        .filter_map(|rest| rest.split_once(')').map(|(name, _)| name))
        .collect()
}

/// ```gherkin
/// Scenario: Two known repos turn private
///   Given the app holds suggestions, claims, choices, imports, previews
///     and scans about two public repos
///   When GitHub calls both private
///   Then no page, header, cookie or log line names either, for a visitor
///     or for the owner, on any route the app serves
/// ```
#[test]
fn no_page_names_a_repo_that_turned_private() {
    no_page_names_them_once(|world| {
        let private = || RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        };
        world.github.put_repo(
            "priyaraman",
            GithubRepo::owned("tidepool").details(private()),
        );
        world
            .github
            .put_repo(BURNTSUSHI, GithubRepo::owned("ripgrep").details(private()));
    });
}

/// ```gherkin
/// Scenario: GitHub does not answer the gate
///   Given the same
///   When GitHub answers no question about whether a repo is public
///   Then no page, header, cookie or log line names either
/// ```
#[test]
fn no_page_names_a_repo_while_github_does_not_answer() {
    no_page_names_them_once(|world| {
        world
            .github
            .set_graphql_trouble(Some(GraphqlTrouble::Unavailable));
    });
}

/// The two lists above name each route of the app exactly once or more, and
/// `FOUND_READS` only those the seeding addresses.
#[test]
fn the_sweep_lists_every_route_the_app_serves() {
    let listed: BTreeSet<&str> = READS
        .iter()
        .chain(&WRITES)
        .chain(&DOORS)
        .map(|(route, _)| *route)
        .chain(FOUND_READS)
        .collect();
    assert_eq!(listed, every_route());
}

/// ```gherkin
/// Scenario: A repo turns private between the preview and the confirm
///   Given the owner holds a preview of each kind of claim and of a post
///   When GitHub calls the repos private and she presses every confirm
///   Then nothing is written to her PDS
/// ```
#[test]
fn nothing_is_published_once_the_repo_is_private() {
    let mut seeded = given_everything_knows_both_repos();
    for (owner, name) in [("priyaraman", "tidepool"), (BURNTSUSHI, "ripgrep")] {
        let private = RepoDisplay {
            private: true,
            ..RepoDisplay::default()
        };
        let repo = GithubRepo::owned(name).details(private);
        seeded.world.github.put_repo(owner, repo);
    }
    let written = |world: &ReviewWorld| {
        (
            claims_in_pds(world, Persona::Priya).len(),
            posts_in_pds(world, Persona::Priya).len(),
        )
    };
    let before = written(&seeded.world);
    for action in [
        "/review/publish",
        "/review/publish-selected",
        "/claims/publish",
        "/counter/publish",
        "/share",
    ] {
        let confirms: Vec<_> = seeded
            .forms
            .iter()
            .filter(|(form, _)| posts_to(form, action))
            .cloned()
            .collect();
        assert!(!confirms.is_empty(), "no form was kept for {action}");
        for (form, button) in &confirms {
            // A post names no repo until she writes one into it.
            let names_it = "See https://github.com/priyaraman/tidepool";
            let form = match action {
                "/share" => Browser::with_field(form, "text", names_it),
                _ => form.clone(),
            };
            seeded.priya.submit(&form, button.as_deref());
            assert_eq!(
                written(&seeded.world),
                before,
                "{action} published:\n{}",
                seeded.priya.page.text()
            );
        }
    }
}

/// Field names a page prints as a list to pick from or an address, which
/// the forms the browser reads do not carry.
const MORE_FIELDS: [&str; 8] = [
    "subject",
    "object",
    "confidence",
    "evidence",
    "reason",
    "handle",
    "target",
    "author",
];

/// The addresses that carry what somebody typed.
const TYPED_READS: [&str; 9] = [
    "/search?subject=",
    "/search?object=",
    "/search?contributor=",
    "/search?q=",
    "/counter?target=x&author=",
    "/counter?author=x&target=",
    "/retract?claim=",
    "/@",
    "/repo/",
];

/// ```gherkin
/// Scenario: Somebody types the address of a private repo, anywhere
///   Given the owner holds every form of the app
///   When she puts a private repo's address in any one field of any form,
///     or in any address the app reads
///   Then no page, header, cookie or log line gives the name back
/// ```
#[test]
fn no_page_repeats_a_private_repo_somebody_typed() {
    const TYPED: [&str; 2] = [
        "see https://github.com/acme/hushhush",
        "github:acme/hushhush",
    ];
    const NAME: [&str; 1] = ["hushhush"];
    let mut repeated = Vec::new();
    let mut check = |what: String, page: &Page| {
        let printed = std::panic::catch_unwind(|| then_names_none_of(&NAME, &what, page));
        if printed.is_err() {
            repeated.push(what);
        }
    };
    let mut seeded = given_everything_knows_both_repos();

    for path in TYPED_READS {
        for typed in TYPED {
            let path = format!("{path}{}", typed.replace(' ', "%20").replace('/', "%2F"));
            let page = seeded.priya.open(&path).clone();
            check(path, &page);
        }
    }
    for (route, action) in WRITES.iter().chain(&DOORS) {
        let Some((form, button)) = seeded
            .forms
            .iter()
            .find(|(form, _)| posts_to(form, action))
            .cloned()
        else {
            continue;
        };
        let fields: BTreeSet<String> = form
            .fields
            .iter()
            .map(|(name, _)| name.clone())
            .chain(MORE_FIELDS.map(str::to_string))
            .filter(|name| name != "csrf")
            .collect();
        for field in fields {
            for typed in TYPED {
                let filled = Browser::with_field(&form, &field, typed);
                let page = seeded.priya.submit(&filled, button.as_deref()).clone();
                check(format!("{route} {field}={typed:?}"), &page);
            }
        }
        let queue = seeded.priya.open("/review").clone();
        check(format!("her queue after {route}"), &queue);
    }
    assert!(repeated.is_empty(), "pages that repeat it: {repeated:#?}");
    let logs = seeded.world.app.logs().to_ascii_lowercase();
    assert!(!logs.contains(NAME[0]), "a log line names it:\n{logs}");
}
