//! T4 recorded-fixture contract (ADR-ADR-002): GitHub and this adapter can
//! change apart, so the real `GET /users/{login}/social_accounts` body (see
//! `crates/test-support/fixtures/github/PROVENANCE.md`) is pinned here. The
//! adapter's PRODUCTION reshape decodes it into the port values, a `bsky.app`
//! entry becomes a Bluesky profile reference WHATEVER its provider slug, and
//! every body the proof must not run on is an API-shape error, which fails
//! closed as GitHub being unreadable.

use adapter_github::client::{parse_social_accounts, SOCIAL_ACCOUNTS_DECODED_LIMIT};
use ports::claim_domain::identity_link::{bluesky_links_of, bluesky_profile_ref};

fn recorded() -> serde_json::Value {
    let path = format!(
        "{}/../test-support/fixtures/github/users_social_accounts.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// An array of `entries` as the endpoint serves one.
fn served(entries: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::Value::Array(entries)
}

fn entry(provider: &str, url: &str) -> serde_json::Value {
    serde_json::json!({ "provider": provider, "url": url })
}

#[test]
fn the_recorded_body_decodes_into_the_port_values_in_server_order() {
    let decoded = parse_social_accounts(&recorded()).expect("the recorded body decodes");

    let served: Vec<(&str, &str)> = decoded
        .iter()
        .map(|account| (account.provider.as_str(), account.url.as_str()))
        .collect();
    assert_eq!(
        served,
        vec![
            ("bluesky", "https://bsky.app/profile/jeff.openlore.dev"),
            ("generic", "https://bsky.app/profile/did:plc:test-jeff"),
            ("mastodon", "https://mastodon.social/@jeffbailey"),
            ("generic", "https://jeffbailey.example/about"),
        ],
        "the entries decode verbatim, in the order GitHub served them"
    );
}

/// The provider slug is a designation, never a decision input: an entry
/// GitHub recognised as Bluesky and one it filed under `generic` both become
/// profile references, and a non-Bluesky URL never does.
#[test]
fn a_bluesky_url_proves_a_reference_whatever_its_provider_slug() {
    let decoded = parse_social_accounts(&recorded()).expect("the recorded body decodes");

    let links = bluesky_links_of(&decoded);

    let subjects: Vec<&str> = links.iter().map(|link| link.subject()).collect();
    assert_eq!(
        subjects,
        vec!["jeff.openlore.dev", "did:plc:test-jeff"],
        "both bsky.app entries count — `bluesky` and `generic` alike — and \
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

/// The fixture's own URLs are exactly what the pure admission rule admits:
/// the handle entry a handle reference, the DID entry a DID reference, and
/// the two non-Bluesky entries nothing at all.
#[test]
fn the_fixture_urls_are_what_the_pure_admission_rule_admits() {
    let decoded = parse_social_accounts(&recorded()).expect("the recorded body decodes");

    let admitted: Vec<Option<String>> = decoded
        .iter()
        .map(|account| bluesky_profile_ref(&account.url).map(|link| link.subject().to_string()))
        .collect();

    assert_eq!(
        admitted,
        vec![
            Some("jeff.openlore.dev".to_string()),
            Some("did:plc:test-jeff".to_string()),
            None,
            None,
        ]
    );
}
