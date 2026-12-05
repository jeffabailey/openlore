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
