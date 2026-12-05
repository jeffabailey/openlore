//! What a browser session may do (ADR-003 §1): the authority it was opened
//! with, what each page needs of it, and the witness a write to her own
//! repo takes. PURE: the session arrives as the row the store read, and
//! every answer is computed from it — no clock, no store, no network.
//!
//! The witness is the point of this module. `PdsWriteWitness` holds a
//! private DID and this module is its ONLY constructor, so a function that
//! takes one cannot be called without a session that in fact holds ATProto
//! authority: "whoever holds her GitHub account writes nothing in her name"
//! is a thing the types refuse to build, not a check somebody must
//! remember at each write.

use review_ports::WebSession;

/// How the person proved who she is for this session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAuthority {
    /// She signed in at her own ATProto provider: this session speaks for
    /// her repo.
    Atproto,
    /// She signed in with a GitHub account connected to her DID (ADR-002
    /// §1): hers to read and review with, and public-writing nothing.
    Github,
}

impl SessionAuthority {
    /// The stored name of this authority — the `web_sessions.authority`
    /// value, written explicitly for every session (K16).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Atproto => "atproto",
            Self::Github => "github",
        }
    }

    /// The authority a stored row names, read back totally: a name this
    /// build never wrote is no authority at all, and a session holding none
    /// may do what a GitHub session may do and not one thing more.
    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "atproto" => Some(Self::Atproto),
            "github" => Some(Self::Github),
            _ => None,
        }
    }
}

/// The authority this live session holds, as its row names it.
pub fn authority_of(session: &WebSession) -> Option<SessionAuthority> {
    SessionAuthority::parse(&session.authority)
}

/// What a page needs of the browser's session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorityNeed {
    /// Anybody, signed in or not: the two doors, the returns from them and
    /// the public profile.
    Public,
    /// Any live session of her own, however she opened it: reading and
    /// running her own review queue.
    AnySession,
    /// A session she opened at her own ATProto provider: everything that
    /// writes to her repo or changes who the app knows her to be.
    Atproto,
}

/// What becomes of a request for a page, given what the browser holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorityVerdict {
    /// Serve it: the handler's own session and anti-forgery refusals decide
    /// the rest, exactly as they did before.
    Serve,
    /// Ask her to sign in with her ATProto account first: she holds a
    /// session, but not one this page may act on.
    StepUp,
}

/// Whether the held session may have this page, or must be stepped up
/// first. A request holding NO session is served: refusing that one is the
/// handler's own answer (the landing page, or a forbidden post), and this
/// decision leaves it exactly as it was.
pub fn may_serve(need: AuthorityNeed, session: Option<&WebSession>) -> AuthorityVerdict {
    match (need, session) {
        (AuthorityNeed::Public | AuthorityNeed::AnySession, _) => AuthorityVerdict::Serve,
        (AuthorityNeed::Atproto, None) => AuthorityVerdict::Serve,
        (AuthorityNeed::Atproto, Some(session)) => match authority_of(session) {
            Some(SessionAuthority::Atproto) => AuthorityVerdict::Serve,
            Some(SessionAuthority::Github) | None => AuthorityVerdict::StepUp,
        },
    }
}

/// The evidence that this session may write to ONE named DID's repo. Its
/// DID is private and only [`pds_write_witness`] builds it, so a write
/// function that asks for one is unreachable without the authority.
///
/// No `Default` and no deserialization: a witness exists only where a
/// session yielded it (the `pds_write_needs_write_witness` check keeps it
/// that way).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdsWriteWitness {
    owner_did: String,
}

impl PdsWriteWitness {
    /// The one DID this witness speaks for.
    pub fn owner_did(&self) -> &str {
        &self.owner_did
    }
}

/// Why a session yields no write witness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoWriteAuthority {
    /// It was opened with GitHub, or with an authority this build does not
    /// know: either way it never writes to her repo. She is asked to sign
    /// in with her ATProto account, which gives her a new session (L9).
    NotAtproto,
}

/// The witness for this session, or why there is none: an ATProto session
/// yields a witness for exactly its own owner DID, and nothing else yields
/// one at all (L1).
pub fn pds_write_witness(session: &WebSession) -> Result<PdsWriteWitness, NoWriteAuthority> {
    match authority_of(session) {
        Some(SessionAuthority::Atproto) => Ok(PdsWriteWitness {
            owner_did: session.owner_did.clone(),
        }),
        Some(SessionAuthority::Github) | None => Err(NoWriteAuthority::NotAtproto),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A name no build of this app ever wrote into the column.
    const UNKNOWN_AUTHORITY: &str = "passkey";

    fn session(authority: &str, owner_did: &str) -> WebSession {
        WebSession {
            owner_did: owner_did.to_string(),
            handle: "priya.example".to_string(),
            csrf_hash: "csrf".to_string(),
            authority: authority.to_string(),
            opened_github_user_id: None,
        }
    }

    fn arb_session() -> impl Strategy<Value = WebSession> {
        (
            prop::sample::select(vec![
                SessionAuthority::Atproto.as_str(),
                SessionAuthority::Github.as_str(),
                UNKNOWN_AUTHORITY,
            ]),
            "[a-z:0-9.]{0,40}",
            "[a-z.]{0,20}",
            "[0-9a-f]{0,64}",
            prop::option::of(1u64..=u64::from(u32::MAX)),
        )
            .prop_map(
                |(authority, owner_did, handle, csrf_hash, opened_github_user_id)| WebSession {
                    owner_did,
                    handle,
                    csrf_hash,
                    authority: authority.to_string(),
                    opened_github_user_id,
                },
            )
    }

    proptest! {
        /// Universe: every web-session row the store can read back — the two
        /// authorities it writes and a name it never wrote, any owner DID,
        /// handle and CSRF hash, with and without an opening GitHub account.
        ///
        /// A session yields a write witness EXACTLY when its row says
        /// atproto, and that witness names exactly its own owner DID (L1).
        /// The expectation is computed from the generated row, never by
        /// calling the function under test.
        #[test]
        fn only_an_atproto_session_yields_a_witness_and_only_for_its_own_owner(
            session in arb_session(),
        ) {
            let atproto = session.authority == "atproto";
            let witness = pds_write_witness(&session);
            prop_assert_eq!(
                witness.is_ok(),
                atproto,
                "row {:?} yielded {:?}",
                session.authority,
                witness
            );
            match witness {
                Ok(witness) => prop_assert_eq!(witness.owner_did(), session.owner_did.as_str()),
                Err(why) => prop_assert_eq!(why, NoWriteAuthority::NotAtproto),
            }
            // The opening GitHub account and the handle decide nothing: the
            // same row with either changes no answer.
            let mut other = session.clone();
            other.opened_github_user_id = session.opened_github_user_id.xor(Some(7));
            prop_assert_eq!(pds_write_witness(&other).is_ok(), atproto);
        }

        /// Universe: the authority column's values. A name this build wrote
        /// reads back as the case it wrote, and a name it never wrote reads
        /// back as nothing at all — and a session holding nothing is
        /// refused the witness, exactly as a GitHub one is.
        #[test]
        fn an_authority_reads_back_as_the_case_it_was_written_with(unknown in "[a-z_]{1,12}") {
            prop_assume!(unknown != "atproto" && unknown != "github");
            prop_assert_eq!(
                SessionAuthority::parse(SessionAuthority::Atproto.as_str()),
                Some(SessionAuthority::Atproto)
            );
            prop_assert_eq!(
                SessionAuthority::parse(SessionAuthority::Github.as_str()),
                Some(SessionAuthority::Github)
            );
            prop_assert_eq!(SessionAuthority::parse(&unknown), None);
            prop_assert_eq!(authority_of(&session(&unknown, "did:plc:priya")), None);
            prop_assert_eq!(
                pds_write_witness(&session(&unknown, "did:plc:priya")),
                Err(NoWriteAuthority::NotAtproto)
            );
        }
    }

    /// The cases the law names, as themselves: a GitHub session whose owner
    /// DID is non-empty yields nothing, an ATProto one yields its own DID,
    /// and a GitHub session with no opening account yields nothing either.
    #[test]
    fn the_named_cases_of_the_write_witness() {
        let github = session("github", "did:plc:priya");
        assert_eq!(
            pds_write_witness(&github),
            Err(NoWriteAuthority::NotAtproto),
            "a GitHub session with a real owner DID still writes nothing"
        );
        assert_eq!(github.opened_github_user_id, None);
        let atproto = session("atproto", "did:plc:priya");
        assert_eq!(
            pds_write_witness(&atproto).map(|w| w.owner_did().to_string()),
            Ok("did:plc:priya".to_string())
        );
    }

    /// What each need does with what the browser holds: a public or
    /// any-session page is served to anybody, and an ATProto-only page is
    /// served only to an ATProto session — a request holding no session at
    /// all is left to the handler's own refusal.
    #[test]
    fn an_atproto_only_page_is_served_to_an_atproto_session_alone() {
        let atproto = session("atproto", "did:plc:priya");
        let github = session("github", "did:plc:priya");
        for need in [AuthorityNeed::Public, AuthorityNeed::AnySession] {
            for held in [None, Some(&atproto), Some(&github)] {
                assert_eq!(may_serve(need, held), AuthorityVerdict::Serve, "{need:?}");
            }
        }
        assert_eq!(
            may_serve(AuthorityNeed::Atproto, Some(&atproto)),
            AuthorityVerdict::Serve
        );
        assert_eq!(
            may_serve(AuthorityNeed::Atproto, Some(&github)),
            AuthorityVerdict::StepUp
        );
        assert_eq!(
            may_serve(AuthorityNeed::Atproto, None),
            AuthorityVerdict::Serve
        );
    }
}
