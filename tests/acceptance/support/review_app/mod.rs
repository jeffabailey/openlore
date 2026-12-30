//! Shared harness for the bluesky-claim-review-app acceptance suites
//! (DISTILL 2026-10-04).
//!
//! Included by each `review_app_*.rs` suite with
//! `#[path = "support/review_app/mod.rs"] mod review_app;` so the light suites
//! do not compile the 19k-line `support/mod.rs` (only the suites that also
//! drive the `openlore` CLI read path add `mod support;`).
//!
//! * [`domain`] — typed personas / philosophies / suggestions (Mandate-12 SSOT)
//! * [`app`]    — the REAL `openlore-review-app` process (third composition root)
//! * [`browser`] / [`html`] — a JS-less browser over the app's HTTP driving port
//! * [`world`]  — the hermetic world + the chained step vocabulary
//!
//! No scenario opens the app's private store. The one exception is
//! observational and file-level: the review-app-repos-and-accounts migration
//! scenarios list and compare the backup files the update leaves beside the
//! store (`repos_and_accounts::store_backups` / `backup_bytes`) and start a
//! fresh app on such a copy.
//!
//! Driven-external systems are faked in `openlore-test-support`
//! (`FakeAtprotoNetwork`, `FakeGithubAccounts`); nothing internal is mocked.

#![allow(dead_code, unused_imports)]

pub mod app;
pub mod browser;
pub mod claim_index;
pub mod domain;
pub mod github_oauth;
pub mod html;
pub mod identity_link;
pub mod repo_page;
pub mod world;

#[path = "../../../common/state_delta.rs"]
pub mod state_delta;

pub use app::{AppSettings, ReviewApp, Startup};
pub use browser::{Browser, Page};
pub use domain::*;
pub use github_oauth::*;
pub use identity_link::*;
pub use repo_page::*;
pub use world::*;

// review-app-repos-and-accounts (DISTILL 2026-10-19): accounts, repo choices
// and imports vocabulary; suites `use review_app::repos_and_accounts::*`.
pub mod repos_and_accounts;
