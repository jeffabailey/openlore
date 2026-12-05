//! The pure decisions of a GitHub authorization in flight (ADR-003 §2):
//! why it was started, how long it answers, and what a return carrying a
//! state, arriving in a browser, may do. PURE: no clock, no store, no
//! network — `now` and the row arrive as data.
//!
//! The purpose is a closed sum carrying the DID inside its connect case, so
//! a connect return has no way to reach the sign-in effect and a sign-in
//! return has no DID to link to: purpose confusion is unrepresentable rather
//! than guarded against.

/// How long an authorization in flight answers, in seconds: the same ten
/// minutes an ATProto authorization gets.
pub const GITHUB_AUTH_LIFE_SECS: i64 = 10 * 60;

/// Why a GitHub authorization was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubAuthPurpose {
    /// Open a session for whoever approves it.
    SignIn,
    /// Record the approving GitHub account as this DID's.
    Connect { owner_did: String },
}

impl GithubAuthPurpose {
    /// The stored name of this purpose.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SignIn => "signin",
            Self::Connect { .. } => "connect",
        }
    }

    /// The DID a connect was started for; a sign-in names none.
    pub fn owner_did(&self) -> Option<&str> {
        match self {
            Self::SignIn => None,
            Self::Connect { owner_did } => Some(owner_did),
        }
    }
}

/// The purpose a stored row names, read back totally: a name this build
/// never wrote, or a connect row naming no DID, does not parse — and a
/// return on a row that does not parse is refused rather than guessed.
pub fn purpose_of(purpose: &str, owner_did_expected: Option<&str>) -> Option<GithubAuthPurpose> {
    match (purpose, owner_did_expected.filter(|did| !did.is_empty())) {
        ("signin", None) => Some(GithubAuthPurpose::SignIn),
        ("connect", Some(owner_did)) => Some(GithubAuthPurpose::Connect {
            owner_did: owner_did.to_string(),
        }),
        _ => None,
    }
}

/// An authorization to start: what the row holds and what the browser is
/// given. The state secret is both the `state` the authorization carries and
/// the value set in the browser, so only the browser that asked can finish
/// it; the row is keyed by its hash, so a reader of the file cannot replay
/// one. Generating the secret and hashing it are the shell's (ADR-007).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingGithubAuth {
    pub purpose: GithubAuthPurpose,
    /// The state the authorization carries and the browser holds.
    pub state_secret: String,
    /// Unix seconds after which it answers nothing.
    pub expires_at: i64,
}

/// The authorization to start now for `purpose`, bound to `state_secret`.
pub fn pending(purpose: GithubAuthPurpose, state_secret: String, now: i64) -> PendingGithubAuth {
    PendingGithubAuth {
        purpose,
        state_secret,
        expires_at: now + GITHUB_AUTH_LIFE_SECS,
    }
}

/// Whether the browser the return arrived in is the one the authorization
/// was bound to: it must carry exactly the state the return names. Nothing
/// is spent for a browser that is not it — the row is not its row to spend.
pub fn bound_to_this_browser(held: Option<&str>, returned_state: &str) -> bool {
    !returned_state.is_empty() && held == Some(returned_state)
}

/// What GitHub's return says the person decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubAnswer {
    /// She approved: the return carries a code.
    Approved,
    /// She declined, or GitHub sent an error instead of a code.
    Declined,
}

/// The authorization a return was spent on, as the row recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpentGithubAuth {
    pub purpose: GithubAuthPurpose,
    pub expires_at: i64,
}

/// What a return's FIRST decision says: whether the authorization it names
/// may be spent at all. Nothing is read, spent or written for a browser the
/// authorization was not bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnStep {
    /// This is the browser that asked: take the authorization the state
    /// names, once, and let [`may_act`] decide what it may do.
    Spend,
    /// Not this browser's return: nothing at all, for this reason.
    Nothing(GithubAuthRefusal),
}

/// Whether a return arriving in this browser may spend anything: the
/// binding is decided BEFORE the authorization is touched, so a stranger
/// holding a valid code cannot use up somebody's authorization (B4).
pub fn before_spending(held: Option<&str>, returned_state: &str) -> ReturnStep {
    if bound_to_this_browser(held, returned_state) {
        ReturnStep::Spend
    } else {
        ReturnStep::Nothing(GithubAuthRefusal::NotThisBrowser)
    }
}

/// What a return may do, once the browser is the one that asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubAct {
    /// Open a session for the GitHub account that approved.
    SignIn,
    /// Record the GitHub account that approved as this DID's.
    Connect { owner_did: String },
    /// Nothing at all, for this reason.
    Nothing(GithubAuthRefusal),
}

/// Why a return does nothing. Each is told to the person as the same
/// "that link has expired or was already used" where it is not her own
/// decision; nothing changed either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubAuthRefusal {
    /// The state names no authorization in flight: unknown, or already
    /// spent by an earlier return.
    NotInFlight,
    /// The authorization is older than its life.
    Expired,
    /// The return arrived in a browser the authorization was not bound to.
    NotThisBrowser,
    /// She said no at GitHub.
    Declined,
    /// GitHub would not say who approved it (the exchange or the identity
    /// read failed, or answered a body naming no account).
    GithubUnavailable,
}

/// What the return may do: nothing at all unless an authorization in flight
/// was taken, it is still inside its life, and she approved it. The purpose
/// the row recorded decides which one effect follows, and there is no arm
/// that does both.
pub fn may_act(spent: Option<SpentGithubAuth>, answer: GithubAnswer, now: i64) -> GithubAct {
    match (spent, answer) {
        (None, _) => GithubAct::Nothing(GithubAuthRefusal::NotInFlight),
        (Some(auth), _) if auth.expires_at <= now => GithubAct::Nothing(GithubAuthRefusal::Expired),
        (Some(_), GithubAnswer::Declined) => GithubAct::Nothing(GithubAuthRefusal::Declined),
        (Some(auth), GithubAnswer::Approved) => match auth.purpose {
            GithubAuthPurpose::SignIn => GithubAct::SignIn,
            GithubAuthPurpose::Connect { owner_did } => GithubAct::Connect { owner_did },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn spent(purpose: GithubAuthPurpose, expires_at: i64) -> Option<SpentGithubAuth> {
        Some(SpentGithubAuth {
            purpose,
            expires_at,
        })
    }

    fn connect(owner_did: &str) -> GithubAuthPurpose {
        GithubAuthPurpose::Connect {
            owner_did: owner_did.to_string(),
        }
    }

    /// The three cases the law names, as themselves: a connect with a
    /// matching cookie links and opens nothing, a signin with a mismatched
    /// cookie does neither and spends nothing, and an unknown state with a
    /// matching cookie is not in flight.
    #[test]
    fn the_named_cases_of_a_return() {
        let now = 1_700_000_000;
        let expires_at = now + GITHUB_AUTH_LIFE_SECS;
        assert_eq!(before_spending(Some("s"), "s"), ReturnStep::Spend);
        assert_eq!(
            may_act(
                spent(connect("did:plc:priya"), expires_at),
                GithubAnswer::Approved,
                now
            ),
            GithubAct::Connect {
                owner_did: "did:plc:priya".to_string()
            }
        );
        assert_eq!(
            before_spending(Some("another"), "s"),
            ReturnStep::Nothing(GithubAuthRefusal::NotThisBrowser)
        );
        assert_eq!(
            may_act(None, GithubAnswer::Approved, now),
            GithubAct::Nothing(GithubAuthRefusal::NotInFlight)
        );
    }

    proptest! {
        /// Universe: every moment around one authorization's expiry. It
        /// answers while it is inside its life and NOTHING at or after the
        /// moment it expires — the last second is not a grace second
        /// (ADR-003 §2). No scenario can hold a browser for ten minutes, so
        /// this is where the boundary is observed.
        #[test]
        fn an_authorization_answers_before_its_expiry_and_nothing_at_or_after_it(
            started in 1_700_000_000i64..1_900_000_000, over in 0i64..600,
        ) {
            let expires_at = started + GITHUB_AUTH_LIFE_SECS;
            let inside = expires_at - 1;
            prop_assert_eq!(
                may_act(spent(connect("did:plc:priya"), expires_at), GithubAnswer::Approved, inside),
                GithubAct::Connect { owner_did: "did:plc:priya".to_string() }
            );
            prop_assert_eq!(
                may_act(spent(connect("did:plc:priya"), expires_at), GithubAnswer::Approved, expires_at),
                GithubAct::Nothing(GithubAuthRefusal::Expired)
            );
            prop_assert_eq!(
                may_act(spent(connect("did:plc:priya"), expires_at), GithubAnswer::Approved, expires_at + over),
                GithubAct::Nothing(GithubAuthRefusal::Expired)
            );
            // Her own "no" is told as her own decision, not as an expiry.
            prop_assert_eq!(
                may_act(spent(GithubAuthPurpose::SignIn, expires_at), GithubAnswer::Declined, inside),
                GithubAct::Nothing(GithubAuthRefusal::Declined)
            );
            // Nothing in flight: nothing happens, whatever GitHub says.
            prop_assert_eq!(
                may_act(None, GithubAnswer::Approved, inside),
                GithubAct::Nothing(GithubAuthRefusal::NotInFlight)
            );
        }

        /// Universe: the purpose names a stored row can carry. A connect
        /// row names the DID it was started for and a sign-in row names
        /// none; every other pairing, and every name this build never
        /// wrote, does not parse — so a row cannot be read as a connect to
        /// nobody (C3).
        #[test]
        fn a_row_parses_only_as_the_purpose_it_was_written_with(
            did in "did:plc:[a-z]{4,12}", unknown in "[a-z]{3,10}",
        ) {
            prop_assume!(unknown != "signin" && unknown != "connect");
            prop_assert_eq!(purpose_of("signin", None), Some(GithubAuthPurpose::SignIn));
            prop_assert_eq!(
                purpose_of("connect", Some(&did)),
                Some(connect(&did))
            );
            prop_assert_eq!(purpose_of("connect", None), None);
            prop_assert_eq!(purpose_of("connect", Some("")), None);
            prop_assert_eq!(purpose_of("signin", Some(&did)), None);
            prop_assert_eq!(purpose_of(&unknown, Some(&did)), None);
            prop_assert_eq!(purpose_of(&unknown, None), None);
        }

        /// Universe: one return, over everything that decides it — the
        /// purpose the row was written with, what the returning browser
        /// holds, whether the state names an authorization in flight, and
        /// what she said at GitHub.
        ///
        /// A spent return does what its stored purpose says and NOTHING
        /// else (L5): a signin row answers a sign-in and never a link, a
        /// connect row answers a link for its own DID and never a session,
        /// and a return in a browser the authorization was not bound to
        /// does neither — and spends nothing on the way. The expected
        /// outcome is read from a table written from the promises, not from
        /// the decision functions.
        #[test]
        fn a_return_does_what_its_purpose_says_and_nothing_else(
            did in "did:plc:[a-z]{4,12}",
            state in "[0-9a-f]{8,32}",
            other in "[0-9a-f]{8,32}",
            signin_purpose in any::<bool>(),
            bound in 0usize..3,
            known_state in any::<bool>(),
            approved in any::<bool>(),
            started in 1_700_000_000i64..1_900_000_000,
        ) {
            prop_assume!(state != other);
            let purpose = if signin_purpose {
                GithubAuthPurpose::SignIn
            } else {
                connect(&did)
            };
            let expires_at = started + GITHUB_AUTH_LIFE_SECS;
            let now = expires_at - 1;
            let held = match bound {
                0 => Some(state.clone()),
                1 => Some(other.clone()),
                _ => None,
            };
            let answer = if approved {
                GithubAnswer::Approved
            } else {
                GithubAnswer::Declined
            };
            // The table of the promises: what each combination may do.
            let this_browser = bound == 0;
            let expected = if !this_browser {
                GithubAct::Nothing(GithubAuthRefusal::NotThisBrowser)
            } else if !known_state {
                GithubAct::Nothing(GithubAuthRefusal::NotInFlight)
            } else if !approved {
                GithubAct::Nothing(GithubAuthRefusal::Declined)
            } else if signin_purpose {
                GithubAct::SignIn
            } else {
                GithubAct::Connect { owner_did: did.clone() }
            };
            // The decision, in the order the app takes it: the binding
            // first, and the row is taken ONLY where that says Spend.
            let mut spent_rows = 0;
            let decided = match before_spending(held.as_deref(), &state) {
                ReturnStep::Nothing(why) => GithubAct::Nothing(why),
                ReturnStep::Spend => {
                    spent_rows += 1;
                    let spent = known_state.then(|| SpentGithubAuth {
                        purpose: purpose.clone(),
                        expires_at,
                    });
                    may_act(spent, answer, now)
                }
            };
            prop_assert_eq!(&decided, &expected);
            // A return that is not this browser's spends nothing at all.
            prop_assert_eq!(spent_rows, usize::from(this_browser));
            // No arm does both: a session OR a link, never one of each.
            match decided {
                GithubAct::SignIn => prop_assert!(signin_purpose),
                GithubAct::Connect { owner_did } => {
                    prop_assert!(!signin_purpose);
                    prop_assert_eq!(owner_did, did);
                }
                GithubAct::Nothing(_) => (),
            }
        }

        /// Universe: what a returning browser carries. Only the browser
        /// holding exactly the state the return names is the one that
        /// asked; no held value matches an empty state, so a return naming
        /// nothing is nobody's (B4).
        #[test]
        fn only_the_browser_holding_that_state_is_the_one_that_asked(
            state in "[0-9a-f]{8,32}", other in "[0-9a-f]{8,32}",
        ) {
            prop_assume!(state != other);
            prop_assert!(bound_to_this_browser(Some(&state), &state));
            prop_assert!(!bound_to_this_browser(Some(&other), &state));
            prop_assert!(!bound_to_this_browser(None, &state));
            prop_assert!(!bound_to_this_browser(Some(""), ""));
            prop_assert!(!bound_to_this_browser(None, ""));
        }
    }
}
