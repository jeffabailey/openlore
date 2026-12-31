//! `GET /search`: public read-only network search over HTTP XRPC (ADR-009).
//!
//! Queries the configured `IndexQueryPort` (`adapter-index-query`), preserves
//! per-author attribution (I-AV-2), and degrades softly when the indexer is
//! unset or unreachable.

use hyper::StatusCode;
use ports::{RepoName, SearchDimension};
use review_domain::network_claim::{
    network_claim_row, repos_named_by, searched_philosophy, shown_rows, NetworkClaimRow,
};
use review_domain::public_repo::ClaimRepos;
use review_domain::views::{self, NavChrome, NavSection, SearchPageView, SearchStatus};

use crate::http::{App, PageRequest, Reply};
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
        return Reply::page(
            StatusCode::OK,
            views::search_page_with_nav(
                &SearchPageView {
                    dimension: dim_name,
                    query_value: "",
                    viewer_did,
                    status: SearchStatus::Idle,
                    hidden: false,
                },
                nav,
            ),
        );
    }
    let typed = ClaimRepos::of(trimmed, &[]);
    let Some(client) = &app.index_query else {
        return Reply::page(
            StatusCode::SERVICE_UNAVAILABLE,
            views::search_page_with_nav(
                &SearchPageView {
                    dimension: dim_name,
                    query_value: shown_query(app, &typed, trimmed).await,
                    viewer_did,
                    status: SearchStatus::Unavailable(views::SEARCH_UNAVAILABLE_NOTICE),
                    hidden: false,
                },
                nav,
            ),
        );
    };
    // The philosophy dimension resolves a short name or alias to the one
    // object id its claims are stored under (ADR-015 D6); every other
    // dimension is searched exactly as typed. The box keeps `trimmed`
    // either way: a person reads back what they typed.
    let (dimension, searched) = match dim_name {
        "subject" => (SearchDimension::Subject, trimmed.to_string()),
        "contributor" => (SearchDimension::Contributor, trimmed.to_string()),
        _ => (SearchDimension::Object, searched_philosophy(trimmed)),
    };
    match client.search(dimension, &searched, None).await {
        Ok(raw) => {
            let found: Vec<NetworkClaimRow> = raw.results.iter().map(network_claim_row).collect();
            // ADR-016 D3: a row about a repo GitHub has not just called
            // public is left out, and so is the repo name in the box. The
            // page says that something is hidden, and never which repo or
            // how many.
            let mut names: Vec<RepoName> = typed.names().cloned().collect();
            names.extend(repos_named_by(&found));
            names.sort();
            names.dedup();
            let answer = app.public_repos.public(app.github.as_ref(), &names).await;
            let (rows, hidden) = shown_rows(&found, &answer);
            Reply::page(
                StatusCode::OK,
                views::search_page_with_nav(
                    &SearchPageView {
                        dimension: dim_name,
                        query_value: if typed.shows(&answer) { trimmed } else { "" },
                        viewer_did,
                        status: SearchStatus::Results(&rows),
                        hidden,
                    },
                    nav,
                ),
            )
        }
        Err(_) => Reply::page(
            StatusCode::SERVICE_UNAVAILABLE,
            views::search_page_with_nav(
                &SearchPageView {
                    dimension: dim_name,
                    query_value: shown_query(app, &typed, trimmed).await,
                    viewer_did,
                    status: SearchStatus::Unavailable(views::SEARCH_UNAVAILABLE_NOTICE),
                    hidden: false,
                },
                nav,
            ),
        ),
    }
}

/// The typed text for the box of a page with no results: only while GitHub
/// calls every repo it names public (ADR-016 D3).
async fn shown_query<'q>(app: &App, typed: &ClaimRepos, trimmed: &'q str) -> &'q str {
    let answer = app
        .public_repos
        .for_claims(app.github.as_ref(), std::slice::from_ref(typed))
        .await;
    if typed.shows(&answer) {
        trimmed
    } else {
        ""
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
