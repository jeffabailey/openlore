//! Every cli acceptance suite, compiled as ONE test binary.
//!
//! Each file below used to be its own `[[test]]` target. Each of those 101
//! binaries recompiled the shared `support` code (about 31,000 lines) and linked
//! DuckDB separately. As one crate, `support` and the helper modules compile
//! once: cli's test build went from ~58 s to ~11 s (local-dev VM, warm deps).
//!
//! Run one suite with `cargo test -p cli --test acceptance <suite>::`, or with
//! nextest: `cargo nextest run -p cli --test acceptance -E 'test(/^<suite>::/)'`.
//! A new suite is a new file here plus one `#[path] mod` line below; it reaches
//! the shared code as `crate::support` (and `crate::indexer_network`, ...).

// `support` and `review_app` each load `common/state_delta.rs`. The second
// copy is harmless, and `review_app` must stay self-contained because the
// review-app package's own test binaries include it without `support`.
#![allow(clippy::duplicate_mod)]

#[path = "support/indexer_live.rs"]
mod indexer_live;
#[path = "support/indexer_network.rs"]
mod indexer_network;
#[path = "support/review_app/mod.rs"]
mod review_app;
mod support;

#[path = "appview_core.rs"]
mod appview_core;
#[path = "appview_search.rs"]
mod appview_search;
#[path = "claim_compose_advisory.rs"]
mod claim_compose_advisory;
#[path = "contributor_links.rs"]
mod contributor_links;
#[path = "counter_claim.rs"]
mod counter_claim;
#[path = "cross_instance_pull.rs"]
mod cross_instance_pull;
#[path = "federated_query.rs"]
mod federated_query;
#[path = "federation_roundtrip.rs"]
mod federation_roundtrip;
#[path = "github_expanded_harvest.rs"]
mod github_expanded_harvest;
#[path = "github_proof_social_accounts.rs"]
mod github_proof_social_accounts;
#[path = "graph_query_explore.rs"]
mod graph_query_explore;
#[path = "identity_link.rs"]
mod identity_link;
#[path = "identity_link_core.rs"]
mod identity_link_core;
#[path = "identity_link_readers.rs"]
mod identity_link_readers;
#[path = "indexer_deployment_core.rs"]
mod indexer_deployment_core;
#[path = "indexer_deployment_did_list.rs"]
mod indexer_deployment_did_list;
#[path = "indexer_deployment_passes.rs"]
mod indexer_deployment_passes;
#[path = "indexer_deployment_public_surface.rs"]
mod indexer_deployment_public_surface;
#[path = "indexer_deployment_walking_skeleton.rs"]
mod indexer_deployment_walking_skeleton;
#[path = "indexer_ingest.rs"]
mod indexer_ingest;
#[path = "indexer_pass_core.rs"]
mod indexer_pass_core;
#[path = "indexer_per_did_config.rs"]
mod indexer_per_did_config;
#[path = "indexer_per_did_fetch.rs"]
mod indexer_per_did_fetch;
#[path = "indexer_per_did_resilience.rs"]
mod indexer_per_did_resilience;
#[path = "indexer_public_repo_gate.rs"]
mod indexer_public_repo_gate;
#[path = "infer_people.rs"]
mod infer_people;
#[path = "infer_people_evidence_grows.rs"]
mod infer_people_evidence_grows;
#[path = "infer_people_sign.rs"]
mod infer_people_sign;
#[path = "lexicon_conformance.rs"]
mod lexicon_conformance;
#[path = "lexicon_counter_claim.rs"]
mod lexicon_counter_claim;
#[path = "owner_only_signing.rs"]
mod owner_only_signing;
#[path = "owner_only_signing_core.rs"]
mod owner_only_signing_core;
#[path = "owner_only_signing_readers.rs"]
mod owner_only_signing_readers;
#[path = "owner_only_signing_repos.rs"]
mod owner_only_signing_repos;
#[path = "peer_pull.rs"]
mod peer_pull;
#[path = "peer_subscribe.rs"]
mod peer_subscribe;
#[path = "philosophy_add.rs"]
mod philosophy_add;
#[path = "philosophy_alias_triangulation.rs"]
mod philosophy_alias_triangulation;
#[path = "philosophy_show.rs"]
mod philosophy_show;
#[path = "philosophy_vocabulary.rs"]
mod philosophy_vocabulary;
#[path = "public_card.rs"]
mod public_card;
#[path = "publish_init.rs"]
mod publish_init;
#[path = "publish_pull_reconcile.rs"]
mod publish_pull_reconcile;
#[path = "publish_push.rs"]
mod publish_push;
#[path = "publish_roundtrip.rs"]
mod publish_roundtrip;
#[path = "review_app_identity_link_readers.rs"]
mod review_app_identity_link_readers;
#[path = "review_app_self_attested_readers.rs"]
mod review_app_self_attested_readers;
#[path = "review_app_walking_skeleton.rs"]
mod review_app_walking_skeleton;
#[path = "scoring_core.rs"]
mod scoring_core;
#[path = "scrape_auth.rs"]
mod scrape_auth;
#[path = "scrape_candidates.rs"]
mod scrape_candidates;
#[path = "scrape_dependency_pinning.rs"]
mod scrape_dependency_pinning;
#[path = "scrape_docs_substantial.rs"]
mod scrape_docs_substantial;
#[path = "scrape_github.rs"]
mod scrape_github;
#[path = "scrape_github_evidence_rules.rs"]
mod scrape_github_evidence_rules;
#[path = "scrape_person.rs"]
mod scrape_person;
#[path = "scrape_person_command.rs"]
mod scrape_person_command;
#[path = "scrape_real_signal_detection.rs"]
mod scrape_real_signal_detection;
#[path = "scrape_semver_changelog.rs"]
mod scrape_semver_changelog;
#[path = "scrape_sign.rs"]
mod scrape_sign;
#[path = "scrape_test_ci.rs"]
mod scrape_test_ci;
#[path = "scraper_domain.rs"]
mod scraper_domain;
#[path = "search_hide_retracted.rs"]
mod search_hide_retracted;
#[path = "search_self_attested_label.rs"]
mod search_self_attested_label;
#[path = "viewer_cli_concurrent.rs"]
mod viewer_cli_concurrent;
#[path = "viewer_contributor_scoring.rs"]
mod viewer_contributor_scoring;
#[path = "viewer_contributor_scoring_invariants.rs"]
mod viewer_contributor_scoring_invariants;
#[path = "viewer_counter_aware_counts.rs"]
mod viewer_counter_aware_counts;
#[path = "viewer_counter_aware_counts_invariants.rs"]
mod viewer_counter_aware_counts_invariants;
#[path = "viewer_counter_claim_list_flags.rs"]
mod viewer_counter_claim_list_flags;
#[path = "viewer_counter_claim_list_flags_invariants.rs"]
mod viewer_counter_claim_list_flags_invariants;
#[path = "viewer_counter_claim_threads.rs"]
mod viewer_counter_claim_threads;
#[path = "viewer_counter_claim_threads_invariants.rs"]
mod viewer_counter_claim_threads_invariants;
#[path = "viewer_counter_flags_graph_surfaces.rs"]
mod viewer_counter_flags_graph_surfaces;
#[path = "viewer_counter_flags_graph_surfaces_invariants.rs"]
mod viewer_counter_flags_graph_surfaces_invariants;
#[path = "viewer_counter_flags_score_surface.rs"]
mod viewer_counter_flags_score_surface;
#[path = "viewer_counter_flags_score_surface_invariants.rs"]
mod viewer_counter_flags_score_surface_invariants;
#[path = "viewer_graph_traversal.rs"]
mod viewer_graph_traversal;
#[path = "viewer_graph_traversal_invariants.rs"]
mod viewer_graph_traversal_invariants;
#[path = "viewer_htmx.rs"]
mod viewer_htmx;
#[path = "viewer_htmx_invariants.rs"]
mod viewer_htmx_invariants;
#[path = "viewer_invariants.rs"]
mod viewer_invariants;
#[path = "viewer_landing_dashboard.rs"]
mod viewer_landing_dashboard;
#[path = "viewer_landing_dashboard_invariants.rs"]
mod viewer_landing_dashboard_invariants;
#[path = "viewer_linked_identity.rs"]
mod viewer_linked_identity;
#[path = "viewer_linked_identity_invariants.rs"]
mod viewer_linked_identity_invariants;
#[path = "viewer_network_search.rs"]
mod viewer_network_search;
#[path = "viewer_network_search_invariants.rs"]
mod viewer_network_search_invariants;
#[path = "viewer_peer_counter_aware_counts.rs"]
mod viewer_peer_counter_aware_counts;
#[path = "viewer_peer_counter_aware_counts_invariants.rs"]
mod viewer_peer_counter_aware_counts_invariants;
#[path = "viewer_peer_subscriptions.rs"]
mod viewer_peer_subscriptions;
#[path = "viewer_peer_subscriptions_invariants.rs"]
mod viewer_peer_subscriptions_invariants;
#[path = "viewer_persistent_left_nav.rs"]
mod viewer_persistent_left_nav;
#[path = "viewer_persistent_left_nav_invariants.rs"]
mod viewer_persistent_left_nav_invariants;
#[path = "viewer_philosophies.rs"]
mod viewer_philosophies;
#[path = "viewer_philosophies_invariants.rs"]
mod viewer_philosophies_invariants;
#[path = "viewer_scrape.rs"]
mod viewer_scrape;
#[path = "viewer_search_follow_state.rs"]
mod viewer_search_follow_state;
#[path = "viewer_search_follow_state_invariants.rs"]
mod viewer_search_follow_state_invariants;
#[path = "viewer_search_full_follow_state.rs"]
mod viewer_search_full_follow_state;
#[path = "viewer_search_full_follow_state_invariants.rs"]
mod viewer_search_full_follow_state_invariants;
#[path = "viewer_search_hide_retracted.rs"]
mod viewer_search_hide_retracted;
#[path = "viewer_store.rs"]
mod viewer_store;
#[path = "walking_skeleton.rs"]
mod walking_skeleton;
