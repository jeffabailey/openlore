//! `review-domain` — the PURE review/consent core of the hosted review app
//! (bluesky-claim-review-app, component-boundaries §1).
//!
//! No I/O, no async, no clock, no randomness: time and ids are passed in.
//! The composition root (`openlore-review-app`) decides nothing; every
//! business branch and every page body lives here.

#![forbid(unsafe_code)]

pub mod budget;
pub mod edits;
pub mod failed_write;
pub mod github_auth;
pub mod kpi;
pub mod lifecycle;
pub mod link_plan;
/// One attributed claim the network index serves, as a page renders it.
pub mod network_claim;
pub mod ownership;
pub mod plans;
pub mod public_repo;
pub mod published;
pub mod reconcile;
/// public-repo-page (ADR-014): the public repo page's projection and states.
pub mod repo_page;
pub mod repo_scope;
pub mod repo_sweep;
/// What a person typed into the search box, read (ADR-009 S1–S6).
pub mod search_query;
pub mod selection;
pub mod session;
pub mod share;
pub mod signin;
pub mod views;

/// `dependency-pinning` of `org.openlore.philosophy.dependency-pinning`.
pub(crate) fn philosophy_slug(object: &str) -> &str {
    object.rsplit('.').next().unwrap_or(object)
}
