//! T4 recorded-fixture contract (ADR-ADR-002): GitHub and this adapter can
//! change apart, so LIVE `GET /users/{login}/social_accounts` bodies are
//! pinned here — recorded unauthenticated on 2026-12-01, verbatim, with
//! their URLs and headers in `crates/test-support/fixtures/github/PROVENANCE.md`.
//! The adapter's PRODUCTION reshape decodes them into the port values, a
//! `bsky.app` entry becomes a Bluesky profile reference WHATEVER its provider
//! slug, and every body the proof must not run on is an API-shape error,
//! which fails closed as GitHub being unreadable.
//!
//! Two of those facts cannot be captured, because no real profile can be made
//! to serve them on demand: a DID-form profile link, and a Bluesky link filed
//! under another slug. They are read from a fixture PROVENANCE.md labels
//! hand-authored, in the live shape; the malformed bodies are built here,
//! since GitHub serves none of them.

use adapter_github::client::{parse_social_accounts, SOCIAL_ACCOUNTS_DECODED_LIMIT};
use ports::claim_domain::identity_link::{bluesky_links_of, bluesky_profile_ref};

/// One recorded body, by fixture name.
fn fixture(name: &str) -> serde_json::Value {
    let path = format!(
        "{}/../test-support/fixtures/github/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The LIVE body of a profile listing a Bluesky link beside another
/// platform (`users_social_accounts.json`, recorded from
/// api.github.com/users/mackuba/social_accounts).
fn recorded() -> serde_json::Value {
    fixture("users_social_accounts.json")
}

/// The LIVE body of a profile listing one Bluesky link
/// (`users_social_accounts_single.json`, from .../users/bnewbold/...).
fn recorded_single() -> serde_json::Value {
    fixture("users_social_accounts_single.json")
}

/// The HAND-AUTHORED body in the live shape, for the two cases no live
/// profile serves: a DID-form link, and a Bluesky link under `generic`.
fn synthetic() -> serde_json::Value {
    fixture("users_social_accounts_synthetic.json")
}

/// An array of `entries` as the endpoint serves one.
fn served(entries: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::Value::Array(entries)
}

fn entry(provider: &str, url: &str) -> serde_json::Value {
    serde_json::json!({ "provider": provider, "url": url })
}

#[test]
fn the_live_bodies_decode_into_the_port_values_in_server_order() {
    let decoded = parse_social_accounts(&recorded()).expect("the live body decodes");

    let served: Vec<(&str, &str)> = decoded
        .iter()
        .map(|account| (account.provider.as_str(), account.url.as_str()))
        .collect();
    assert_eq!(
        served,
        vec![
            ("bluesky", "https://bsky.app/profile/mackuba.eu"),
            ("mastodon", "https://martianbase.net/@mackuba"),
        ],
        "the entries decode verbatim, in the order GitHub served them"
    );

    let single = parse_social_accounts(&recorded_single()).expect("the live body decodes");

    assert_eq!(
        single
            .iter()
            .map(|account| (account.provider.as_str(), account.url.as_str()))
            .collect::<Vec<_>>(),
        vec![("bluesky", "https://bsky.app/profile/bnewbold.net")],
        "a one-entry array is the common live shape"
    );
}

/// The provider slug is a designation, never a decision input: on the LIVE
/// body the Bluesky entry counts and the Mastodon one does not, and on the
/// hand-authored body an entry GitHub filed under `generic` counts exactly
/// as the one it recognised.
#[test]
fn a_bluesky_url_proves_a_reference_whatever_its_provider_slug() {
    let live = parse_social_accounts(&recorded()).expect("the live body decodes");

    let subjects: Vec<String> = bluesky_links_of(&live)
        .iter()
        .map(|link| link.subject().to_string())
        .collect();
    assert_eq!(
        subjects,
        vec!["mackuba.eu".to_string()],
        "of a live profile listing two platforms, only the bsky.app entry is \
         a profile reference — the Mastodon one is not"
    );

    let decoded = parse_social_accounts(&synthetic()).expect("the hand-authored body decodes");

    let links = bluesky_links_of(&decoded);

    let subjects: Vec<&str> = links.iter().map(|link| link.subject()).collect();
    assert_eq!(
        subjects,
        vec!["did:plc:test-jeff", "jeff.openlore.dev"],
        "both bsky.app entries count — `generic` and `bluesky` alike — and \
         neither the Mastodon nor the personal-site entry does"
    );
    for slug in ["bluesky", "generic", "anything-github-invents"] {
        let one = parse_social_accounts(&served(vec![entry(
            slug,
            "https://bsky.app/profile/jeff.openlore.dev",
        )]))
        .expect("one entry decodes");
        assert_eq!(
            bluesky_links_of(&one).len(),
            1,
            "the slug {slug:?} decides nothing: the URL does"
        );
    }
}

/// Every body the proof must not run on: a non-array, an entry whose `url`
/// is null or missing, an entry with no `provider`, and a list over the
/// decoded bound. Each is an API-shape error, so the caller fails closed and
/// records nothing rather than reading a short or empty list as "no link".
#[test]
fn a_body_that_is_not_an_array_of_entries_is_an_api_shape_error() {
    let over_the_bound = served(
        (0..=SOCIAL_ACCOUNTS_DECODED_LIMIT)
            .map(|i| entry("generic", &format!("https://example.invalid/{i}")))
            .collect(),
    );
    for (case, body) in [
        (
            "an object instead of an array",
            serde_json::json!({ "provider": "bluesky", "url": "https://bsky.app/profile/x.y" }),
        ),
        ("a string instead of an array", serde_json::json!("none")),
        ("null instead of an array", serde_json::Value::Null),
        (
            "an entry with a null url",
            served(vec![serde_json::json!({
                "provider": "bluesky",
                "url": serde_json::Value::Null
            })]),
        ),
        (
            "an entry with no url",
            served(vec![serde_json::json!({ "provider": "bluesky" })]),
        ),
        (
            "an entry with no provider",
            served(vec![
                serde_json::json!({ "url": "https://bsky.app/profile/x.y" }),
            ]),
        ),
        ("one entry over the decoded bound", over_the_bound),
    ] {
        assert!(
            parse_social_accounts(&body).is_err(),
            "[{case}] a proof never runs on a body GitHub did not serve as an \
             array of at most {SOCIAL_ACCOUNTS_DECODED_LIMIT} {{provider, url}} entries"
        );
    }
}

/// The bound itself is served, not refused: exactly as many entries as are
/// decoded is a valid body, and of those only the first few Bluesky links
/// are ever looked at.
#[test]
fn exactly_the_decoded_bound_is_served() {
    let at_the_bound = served(
        (0..SOCIAL_ACCOUNTS_DECODED_LIMIT)
            .map(|i| {
                entry(
                    "generic",
                    &format!("https://bsky.app/profile/handle{i}.example.com"),
                )
            })
            .collect(),
    );

    let decoded = parse_social_accounts(&at_the_bound).expect("the bound is served");

    assert_eq!(decoded.len(), SOCIAL_ACCOUNTS_DECODED_LIMIT);
    assert!(
        bluesky_links_of(&decoded).len() < decoded.len(),
        "a decoded list is not a list of links looked at: the per-check link \
         limit is narrower than the decoded bound"
    );
}

/// Every recorded URL is exactly what the pure admission rule admits, live
/// and hand-authored alike: a handle entry a handle reference, a DID entry a
/// DID reference, and every non-Bluesky entry nothing at all.
#[test]
fn the_recorded_urls_are_what_the_pure_admission_rule_admits() {
    let admitted = |body: serde_json::Value| -> Vec<Option<String>> {
        parse_social_accounts(&body)
            .expect("the body decodes")
            .iter()
            .map(|account| bluesky_profile_ref(&account.url).map(|link| link.subject().to_string()))
            .collect()
    };

    assert_eq!(
        admitted(recorded()),
        vec![Some("mackuba.eu".to_string()), None],
        "live: the Bluesky link is admitted, martianbase.net is not"
    );
    assert_eq!(
        admitted(recorded_single()),
        vec![Some("bnewbold.net".to_string())]
    );
    assert_eq!(
        admitted(synthetic()),
        vec![
            Some("did:plc:test-jeff".to_string()),
            Some("jeff.openlore.dev".to_string()),
            None,
            None,
        ]
    );
}
