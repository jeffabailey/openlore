//! `GET /search`: public read-only network search over HTTP XRPC (ADR-009).
//!
//! Queries the configured `IndexQueryPort` (`adapter-index-query`), preserves
//! per-author attribution (I-AV-2), and degrades softly when the indexer is
//! unset or unreachable.

use hyper::StatusCode;
use ports::claim_domain::ReferenceType;
use ports::SearchDimension;
use review_domain::views::{
    self, NavChrome, NavSection, SearchPageView, SearchResultRow, SearchStatus,
};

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
                },
                nav,
            ),
        );
    }
    let Some(client) = &app.index_query else {
        return Reply::page(
            StatusCode::SERVICE_UNAVAILABLE,
            views::search_page_with_nav(
                &SearchPageView {
                    dimension: dim_name,
                    query_value: trimmed,
                    viewer_did,
                    status: SearchStatus::Unavailable(views::SEARCH_UNAVAILABLE_NOTICE),
                },
                nav,
            ),
        );
    };
    let dimension = match dim_name {
        "subject" => SearchDimension::Subject,
        "contributor" => SearchDimension::Contributor,
        _ => SearchDimension::Object,
    };
    match client.search(dimension, trimmed, None).await {
        Ok(raw) => {
            let rows: Vec<SearchResultRow> = raw
                .results
                .into_iter()
                .map(|r| SearchResultRow {
                    cid: r.cid.0,
                    author_did: r.author_did.0,
                    subject: r.subject,
                    object: r.object,
                    confidence_bp: (r.confidence.clamp(0.0, 1.0) * 10_000.0).round() as u16,
                    is_counter: r
                        .references
                        .iter()
                        .any(|rf| rf.ref_type == ReferenceType::Counters),
                })
                .collect();
            Reply::page(
                StatusCode::OK,
                views::search_page_with_nav(
                    &SearchPageView {
                        dimension: dim_name,
                        query_value: trimmed,
                        viewer_did,
                        status: SearchStatus::Results(&rows),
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
                    query_value: trimmed,
                    viewer_did,
                    status: SearchStatus::Unavailable(views::SEARCH_UNAVAILABLE_NOTICE),
                },
                nav,
            ),
        ),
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
