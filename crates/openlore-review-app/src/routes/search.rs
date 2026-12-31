//! `GET /search`: public read-only network search over HTTP XRPC (ADR-009).
//!
//! The EFFECT SHELL of the search (ADR-007): it reads the gate, the
//! directory, GitHub's public profile side and the index, in that order, and
//! carries every answer — outage included — to the pure core as data. What a
//! typed text means is `review_domain::search_query`'s; what the page says
//! is its `findings`'. Nothing is decided here.

use hyper::StatusCode;
use ports::claim_domain::identity_link::{people_named_by, NamedPerson, SocialAccount};
use ports::{GithubError, IdentityLookupError};
use review_domain::budget::github_budget_allows;
use review_domain::network_claim::{network_claim_row, repos_named_by};
use review_domain::public_repo::ShowsOnAPage;
use review_domain::search_query::{
    findings, questions, searched, Answers, Dimension, Person, SearchFindings, SearchNothing,
    Searched,
};
use review_domain::views::{
    self, NavChrome, NavSection, SearchPageView, SearchStatus, SEARCH_DIRECTORY_UNAVAILABLE,
    SEARCH_GITHUB_UNAVAILABLE,
};

use crate::http::{App, PageRequest, Reply};
use crate::limiter::unix_now;
use crate::proof_sources::observation_of;
use crate::routes::signin::{csrf_token_for, current_session, field};

/// `GET /search`: supports `?dim=object|subject|contributor&q=<value>` as well
/// as direct `?object=`, `?subject=`, or `?contributor=` query parameters.
pub(crate) async fn search(app: &App, request: &PageRequest) -> Reply {
    let viewer = current_session(app, request);
    let csrf = viewer.as_ref().map(|(cookie, _)| csrf_token_for(cookie));
    let nav = match (&viewer, &csrf) {
        (Some((_, session)), Some(csrf_token)) => NavChrome::SignedIn {
            handle: &session.handle,
            csrf_token,
            current: Some(NavSection::Search),
        },
        _ => NavChrome::Public {
            current: Some(NavSection::Search),
        },
    };
    let viewer_did = viewer.as_ref().map(|(_, s)| s.owner_did.as_str());
    let (dim_name, query_value) = extract_query(&request.query);
    let trimmed = query_value.trim();
    if trimmed.is_empty() {
        return page(app, dim_name, "", viewer_did, SearchStatus::Idle, nav).await;
    }
    let read = searched(Dimension::chosen(dim_name), trimmed);
    let shown = read.dimension().name();

    // The gate first: no later read, and no text of the page, may name a
    // repo GitHub has not just called public (ADR-016 I-PUB-1).
    let mut answers = Answers::default();
    if let Searched::Repo(name) = &read {
        let answer = app
            .public_repos
            .public(app.repo_gate.as_ref(), std::slice::from_ref(name))
            .await;
        // A repo GitHub says was renamed is searched under its new name
        // (ADR-009 S2); the name that was typed still shows nowhere.
        answers.repo = answer.shown(name).or_else(|| answer.renamed(name));
        answers.repo_refused = answers.repo.is_none();
    }

    // Then the person reads. An outage on either side is "could not be
    // checked", never an empty answer (S7).
    match &read {
        Searched::Person(person) => {
            if let Err(why) = read_person(app, person, &mut answers).await {
                return unavailable(app, shown, trimmed, viewer_did, why, nav).await;
            }
        }
        Searched::Claim { author, .. } => {
            if let Err(why) = read_person(app, author, &mut answers).await {
                return unavailable(app, shown, trimmed, viewer_did, why, nav).await;
            }
        }
        _ => {}
    }

    // Then the index, once per question the pure core asks (S2, S3, S5).
    let Some(client) = &app.index_query else {
        return unavailable(
            app,
            shown,
            trimmed,
            viewer_did,
            views::SEARCH_UNAVAILABLE_NOTICE,
            nav,
        )
        .await;
    };
    for (dimension, value) in questions(&read, trimmed, &answers) {
        match client.search(dimension, &value, None).await {
            Ok(raw) => answers
                .rows
                .extend(raw.results.iter().map(network_claim_row)),
            // One question nobody answered leaves the rest incomplete, and a
            // partial answer read as a whole one is the very report this
            // amendment answers.
            Err(_) => {
                return unavailable(
                    app,
                    shown,
                    trimmed,
                    viewer_did,
                    views::SEARCH_UNAVAILABLE_NOTICE,
                    nav,
                )
                .await
            }
        }
    }

    // Last, the gate over every repo any text of the page would name
    // (ADR-016 D3): the typed text's own, and each row's.
    let mut names = review_domain::search_query::typed_repos(trimmed)
        .names()
        .cloned()
        .collect::<Vec<_>>();
    names.extend(repos_named_by(&answers.rows));
    names.sort();
    names.dedup();
    let gate = app
        .public_repos
        .public(app.repo_gate.as_ref(), &names)
        .await;
    let found: SearchFindings = findings(&read, trimmed, &answers, &gate);
    Reply::page(
        StatusCode::OK,
        views::search_page_with_nav(
            &SearchPageView {
                dimension: found.dimension,
                query_value: &found.query_value,
                viewer_did,
                status: SearchStatus::Answered(&found),
            },
            nav,
        ),
    )
}

/// Read who `person` is, into `answers`; `Err` names what could not be
/// checked at all (S7). A handle goes to the directory; a GitHub login goes
/// to GitHub's own PUBLIC profile side and nowhere else — never to the
/// app's stored account links, which a visitor must not learn of (S4).
async fn read_person(
    app: &App,
    person: &Person,
    answers: &mut Answers,
) -> Result<(), &'static str> {
    match person {
        Person::Did(did) => {
            answers.people.push(did.clone());
            Ok(())
        }
        Person::Handle(handle) => match app.identity.resolve_identity(handle).await {
            Ok(identity) => {
                answers.people.push(identity.did);
                Ok(())
            }
            Err(IdentityLookupError::NotFound) => {
                answers.nothing = Some(SearchNothing::NobodyHasTheHandle(handle.clone()));
                Ok(())
            }
            Err(IdentityLookupError::Unavailable { .. }) => Err(SEARCH_DIRECTORY_UNAVAILABLE),
        },
        Person::GithubLogin(login) => read_github_profile(app, login, answers).await,
    }
}

/// Whom the PUBLIC side of one GitHub profile names (S4): the DID in its
/// bio, and the Bluesky profiles it links to. At most one account read, one
/// social-accounts read, and the pure core's bounded resolutions.
async fn read_github_profile(
    app: &App,
    login: &str,
    answers: &mut Answers,
) -> Result<(), &'static str> {
    // ADR-014 D5: a public search never spends the last of the server
    // token's budget, which signed-in scans run on. Nothing is started at
    // the floor, so this reads as "GitHub could not be checked" (S7).
    if !github_budget_allows(
        app.github
            .last_rate_budget()
            .map(|budget| (budget.remaining, budget.reset_at)),
        i64::try_from(unix_now()).unwrap_or(i64::MAX),
    ) {
        return Err(SEARCH_GITHUB_UNAVAILABLE);
    }
    let profile = match app.github.read_account(login).await {
        Ok(profile) => profile,
        Err(GithubError::NotFound { .. }) => {
            answers.nothing = Some(SearchNothing::GithubKnowsNoAccount(login.to_string()));
            return Ok(());
        }
        Err(_) => return Err(SEARCH_GITHUB_UNAVAILABLE),
    };
    let observation = observation_of(&profile);
    let accounts: Vec<SocialAccount> = match app.github.read_social_accounts(login).await {
        Ok(accounts) => accounts,
        Err(_) => return Err(SEARCH_GITHUB_UNAVAILABLE),
    };
    let named = people_named_by(&observation, &accounts);
    if named.is_empty() {
        answers.nothing = Some(SearchNothing::ProfileNamesNobody(
            observation.login.to_string(),
        ));
        return Ok(());
    }
    for person in named {
        // GitHub's side alone is evidence that the profile SAYS so, so the
        // page names whose profile said it, whatever the directory answers.
        answers
            .links_to
            .push((observation.login.clone(), person.subject().to_string()));
        match person {
            NamedPerson::Did(did) => answers.people.push(did),
            NamedPerson::Handle(handle) => match app.identity.resolve_identity(&handle).await {
                Ok(identity) => answers.people.push(identity.did),
                // A handle nobody holds is an ANSWER: the profile named
                // somebody who is not there, and the rest still counts.
                Err(IdentityLookupError::NotFound) => {}
                Err(IdentityLookupError::Unavailable { .. }) => {
                    return Err(SEARCH_DIRECTORY_UNAVAILABLE)
                }
            },
        }
    }
    Ok(())
}

/// The page for a search nothing could be checked for (S7): status 503, its
/// own sentence, and never "no matching claims".
async fn unavailable(
    app: &App,
    dimension: &'static str,
    trimmed: &str,
    viewer_did: Option<&str>,
    why: &'static str,
    nav: NavChrome<'_>,
) -> Reply {
    let box_text = gated_box(app, trimmed).await;
    Reply::page(
        StatusCode::SERVICE_UNAVAILABLE,
        views::search_page_with_nav(
            &SearchPageView {
                dimension,
                query_value: &box_text,
                viewer_did,
                status: SearchStatus::Unavailable(why),
            },
            nav,
        ),
    )
}

/// A page with no findings of its own.
async fn page(
    app: &App,
    dimension: &'static str,
    trimmed: &str,
    viewer_did: Option<&str>,
    status: SearchStatus<'_>,
    nav: NavChrome<'_>,
) -> Reply {
    let box_text = gated_box(app, trimmed).await;
    Reply::page(
        StatusCode::OK,
        views::search_page_with_nav(
            &SearchPageView {
                dimension,
                query_value: &box_text,
                viewer_did,
                status,
            },
            nav,
        ),
    )
}

/// What the box may read back when there are no findings to decide it: the
/// typed text, only while GitHub calls every repo it names public
/// (ADR-016 D3).
async fn gated_box(app: &App, trimmed: &str) -> String {
    let typed = review_domain::search_query::typed_repos(trimmed);
    let names: Vec<ports::RepoName> = typed.names().cloned().collect();
    let answer = app
        .public_repos
        .public(app.repo_gate.as_ref(), &names)
        .await;
    if typed.shows(&answer) {
        trimmed.to_string()
    } else {
        String::new()
    }
}

fn extract_query(query: &[(String, String)]) -> (&'static str, String) {
    if let Some(v) = field(query, "object").filter(|s| !s.trim().is_empty()) {
        return ("object", v);
    }
    if let Some(v) = field(query, "subject").filter(|s| !s.trim().is_empty()) {
        return ("subject", v);
    }
    if let Some(v) = field(query, "contributor").filter(|s| !s.trim().is_empty()) {
        return ("contributor", v);
    }
    let dim = match field(query, "dim").as_deref() {
        Some("subject") => "subject",
        Some("contributor") => "contributor",
        _ => "object",
    };
    (dim, field(query, "q").unwrap_or_default())
}
