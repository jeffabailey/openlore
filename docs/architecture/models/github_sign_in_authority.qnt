// GitHub sign-in beside ATProto sign-in: which authority a browser session
// holds, what each authority may do, and what a removed GitHub account
// takes away. Authority: docs/product/architecture/ADR-093.md, ADR-094.md
// (the nwdes-owned ADR series). Cite this model by its own path.
//
// Replay, from a copy outside the repository:
//   quint typecheck github_sign_in_authority.qnt
//   quint verify    github_sign_in_authority.qnt --invariant=<INV> --max-steps=8
//   quint run       github_sign_in_authority.qnt --invariant=<WITNESS> \
//                   --max-steps=12 --max-samples=20000
// where INV is one of noPdsWriteWithoutAtprotoAuthority,
// githubSessionOwnerIsItsLinkedDid, oneOwnerPerClaimedGithubId,
// removedAccountHasNoLiveSession, linksOnlyFromAtprotoAuthority,
// purposeDecidesTheOutcome, noCallbackFromAnotherBrowser,
// everyCookieKeepsOneAuthority, and WITNESS is one of
// githubSignInIsImpossible, publishAfterStepUpIsImpossible,
// oauthProofPublishIsImpossible, whose counterexamples ARE the witnesses.
//
// The protocol. An ATProto sign-in is the only way to a session that may
// write to the PDS. From such a session the person connects a GitHub
// account through GitHub OAuth (purpose `connect`), which records the
// OAuth proof; that proof alone lets a publish pass the ownership gate,
// with nothing in the GitHub bio. A GitHub sign-in (purpose `signin`)
// opens a session for the one DID the GitHub account is OAuth-linked to;
// it may read but never write, and a step-up starts a FRESH ATProto
// session (a new cookie) and ends the GitHub one.
//
// NOT covered: HTTP, cookie bytes, hashing, the handle and URL parsers,
// GitHub's own token endpoint, DuckDB transactions, wall-clock time
// (session expiry is modelled as a nondeterministic end, never as a
// duration), throughput, and the wording of any page.
//
// ghosts (`ghost`): what the run ACTUALLY did — the authority of every PDS
// write, the authority of every link creation, the GitHub accounts a
// removal or a forget took away, the cookies a step-up minted, and whether
// a purpose or a browser binding was ever ignored. Each is a function of
// the action's OBSERVED inputs and its effect, never of the branch a
// decision took, so a verdict can be held against its evidence.
module github_sign_in_authority {
  pure val Dids = Set("d1", "d2")
  pure val Ghs = Set("g1", "g2")
  pure val Slots = Set("s1", "s2")
  pure val Browsers = Set("b1", "b2")
  pure val Cookies = Set(0, 1, 2, 3, 4)

  /// Absent: no DID, no authority, no account, no pending authorization.
  pure val NONE = "none"

  /// A browser session row (`web_sessions`): whose account it opened, the
  /// authority it holds, the GitHub account that opened it (NONE for an
  /// ATProto sign-in), the browser that holds its cookie, and the cookie's
  /// own identity (a new cookie is a new session).
  type Session = {
    owner: str,
    authority: str,
    viaGh: str,
    browser: str,
    cookie: int,
  }

  pure val EMPTY: Session =
    { owner: NONE, authority: NONE, viaGh: NONE, browser: NONE, cookie: -1 }

  /// The one in-flight GitHub authorization: what it is FOR, whose account
  /// a connect is for, and the browser its state is bound to.
  type Pending = { purpose: str, owner: str, browser: str, authority: str }

  pure val NO_PENDING: Pending =
    { purpose: NONE, owner: NONE, browser: NONE, authority: NONE }

  type Ghost = {
    writeAuthorities: Set[str],
    linkAuthorities: Set[str],
    removedGhs: Set[str],
    steppedUpCookies: Set[int],
    connectCreatedSession: bool,
    signinCreatedLink: bool,
    crossBrowserAccepted: bool,
    wroteAfterStepUp: bool,
  }

  pure val NO_GHOST: Ghost = {
    writeAuthorities: Set(),
    linkAuthorities: Set(),
    removedGhs: Set(),
    steppedUpCookies: Set(),
    connectCreatedSession: false,
    signinCreatedLink: false,
    crossBrowserAccepted: false,
    wroteAfterStepUp: false,
  }

  /// gh id -> the DID its OAuth connection proved (NONE: no OAuth link).
  var oauthLink: str -> str
  /// gh id -> the DID its public bio names (NONE: no bio proof).
  var bioVerified: str -> str
  var sessions: str -> Session
  var pending: Pending
  /// cookie -> the authority it was MINTED with (append-only).
  var cookieAuthority: int -> str
  var ghost: Ghost

  // ---------------------------------------------------------------- reads

  pure def ghsOf(link: str -> str, d: str): Set[str] =
    Ghs.filter(g => link.get(g) == d)

  pure def clearViaGh(ss: str -> Session, g: str): str -> Session =
    Slots.mapBy(s => if (ss.get(s).viaGh == g) EMPTY else ss.get(s))

  pure def clearOwner(ss: str -> Session, d: str): str -> Session =
    Slots.mapBy(s => if (ss.get(s).owner == d) EMPTY else ss.get(s))

  /// The next cookie to mint: cookies are minted in order, so the count of
  /// minted ones names the next.
  val nextCookie: int = Cookies.filter(c => cookieAuthority.get(c) != NONE).size()

  /// A GitHub account may be claimed by `d` only while no OTHER DID holds
  /// it by EITHER source: one owner per GitHub id, OAuth proof included
  /// even where the bio proof is absent.
  pure def claimableBy(link: str -> str, bio: str -> str, g: str, d: str): bool = and {
    link.get(g) == NONE or link.get(g) == d,
    bio.get(g) == NONE or bio.get(g) == d,
  }

  /// The ownership gate of a publish: the repo owner's GitHub account
  /// proves the signer by its OAuth connection or by its public bio.
  pure def ownershipProves(link: str -> str, bio: str -> str, g: str, d: str): bool =
    link.get(g) == d or bio.get(g) == d

  // -------------------------------------------------------------- actions

  /// An ATProto sign-in: the only way to a session that may write.
  action atprotoSignIn(d: str, slot: str, br: str): bool = all {
    sessions.get(slot).authority == NONE,
    nextCookie < Cookies.size(),
    sessions' = sessions.set(slot, {
      owner: d, authority: "atproto", viaGh: NONE, browser: br, cookie: nextCookie,
    }),
    cookieAuthority' = cookieAuthority.set(nextCookie, "atproto"),
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    pending' = pending,
    ghost' = ghost,
  }

  /// Start a GitHub authorization to CONNECT an account to this session's
  /// DID. Only an ATProto-authority session may start one.
  action startConnect(slot: str): bool = all {
    pending.purpose == NONE,
    sessions.get(slot).authority == "atproto",
    pending' = {
      purpose: "connect",
      owner: sessions.get(slot).owner,
      browser: sessions.get(slot).browser,
      authority: sessions.get(slot).authority,
    },
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    ghost' = ghost,
  }

  /// Start a GitHub authorization to SIGN IN. Anyone may start one.
  action startSignIn(br: str): bool = all {
    pending.purpose == NONE,
    pending' = { purpose: "signin", owner: NONE, browser: br, authority: NONE },
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    ghost' = ghost,
  }

  /// GitHub returns for a CONNECT: record the OAuth proof. The state is
  /// single-use whatever happens.
  action connectCallback(g: str, br: str): bool = all {
    pending.purpose == "connect",
    br == pending.browser,
    claimableBy(oauthLink, bioVerified, g, pending.owner),
    oauthLink' = oauthLink.set(g, pending.owner),
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    pending' = NO_PENDING,
    ghost' = {
      ...ghost,
      linkAuthorities: ghost.linkAuthorities.union(Set(pending.authority)),
      removedGhs: ghost.removedGhs.exclude(Set(g)),
      signinCreatedLink: ghost.signinCreatedLink or pending.purpose == "signin",
      crossBrowserAccepted: ghost.crossBrowserAccepted or br != pending.browser,
    },
  }

  /// A connect GitHub refuses to admit (another DID holds the account):
  /// the state is spent and nothing else changes.
  action connectCallbackRefused(g: str, br: str): bool = all {
    pending.purpose == "connect",
    br == pending.browser,
    not(claimableBy(oauthLink, bioVerified, g, pending.owner)),
    pending' = NO_PENDING,
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    ghost' = ghost,
  }

  /// GitHub returns for a SIGN IN with an OAuth-linked account: a session
  /// for the one DID that account is linked to, holding GitHub authority.
  action githubSignInCallback(g: str, br: str, slot: str): bool = all {
    pending.purpose == "signin",
    br == pending.browser,
    oauthLink.get(g) != NONE,
    sessions.get(slot).authority == NONE,
    nextCookie < Cookies.size(),
    sessions' = sessions.set(slot, {
      owner: oauthLink.get(g), authority: "github", viaGh: g, browser: br,
      cookie: nextCookie,
    }),
    cookieAuthority' = cookieAuthority.set(nextCookie, "github"),
    pending' = NO_PENDING,
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    ghost' = {
      ...ghost,
      connectCreatedSession: ghost.connectCreatedSession or pending.purpose == "connect",
      crossBrowserAccepted: ghost.crossBrowserAccepted or br != pending.browser,
    },
  }

  /// GitHub returns for a sign-in with an account no DID has OAuth-linked:
  /// refused, and nothing changes but the spent state.
  action githubSignInRefused(g: str, br: str): bool = all {
    pending.purpose == "signin",
    br == pending.browser,
    oauthLink.get(g) == NONE,
    pending' = NO_PENDING,
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    ghost' = ghost,
  }

  /// A return that arrives in a browser the state was not bound to is
  /// refused: the pending authorization is left alone (it is not another
  /// browser's to spend) and nothing changes.
  action callbackFromAnotherBrowser(br: str): bool = all {
    pending.purpose != NONE,
    br != pending.browser,
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    pending' = pending,
    ghost' = ghost,
  }

  /// The DID-in-bio proof, for an account connected no other way. Adding
  /// or re-verifying an account needs ATProto authority.
  action bioVerify(g: str, slot: str): bool = all {
    sessions.get(slot).authority == "atproto",
    claimableBy(oauthLink, bioVerified, g, sessions.get(slot).owner),
    bioVerified' = bioVerified.set(g, sessions.get(slot).owner),
    oauthLink' = oauthLink,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    pending' = pending,
    ghost' = {
      ...ghost,
      linkAuthorities: ghost.linkAuthorities.union(Set(sessions.get(slot).authority)),
      removedGhs: ghost.removedGhs.exclude(Set(g)),
    },
  }

  /// Step up: a FRESH ATProto session in another slot, with a new cookie,
  /// and the GitHub session ended.
  action stepUp(slot: str, free: str): bool = all {
    sessions.get(slot).authority == "github",
    sessions.get(free).authority == NONE,
    free != slot,
    nextCookie < Cookies.size(),
    sessions' = sessions
      .set(free, {
        owner: sessions.get(slot).owner, authority: "atproto", viaGh: NONE,
        browser: sessions.get(slot).browser, cookie: nextCookie,
      })
      .set(slot, EMPTY),
    cookieAuthority' = cookieAuthority.set(nextCookie, "atproto"),
    ghost' = { ...ghost, steppedUpCookies: ghost.steppedUpCookies.union(Set(nextCookie)) },
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    pending' = pending,
  }

  /// Publish to the owner's PDS: ATProto authority AND an ownership proof
  /// for the repo's owner account, both decided in this request.
  action publish(slot: str, g: str): bool = all {
    sessions.get(slot).authority == "atproto",
    ownershipProves(oauthLink, bioVerified, g, sessions.get(slot).owner),
    ghost' = {
      ...ghost,
      writeAuthorities: ghost.writeAuthorities.union(Set(sessions.get(slot).authority)),
      wroteAfterStepUp: ghost.wroteAfterStepUp
        or ghost.steppedUpCookies.contains(sessions.get(slot).cookie),
    },
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    pending' = pending,
  }

  /// A publish a GitHub session asks for: refused, nothing written.
  action publishRefused(slot: str): bool = all {
    sessions.get(slot).authority == "github",
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    sessions' = sessions,
    cookieAuthority' = cookieAuthority,
    pending' = pending,
    ghost' = ghost,
  }

  /// Remove a linked GitHub account: the account goes by BOTH sources and
  /// every session it opened ends at once.
  action removeAccount(slot: str, g: str): bool = all {
    sessions.get(slot).authority == "atproto",
    ownershipProves(oauthLink, bioVerified, g, sessions.get(slot).owner),
    oauthLink' = oauthLink.set(g, NONE),
    bioVerified' = bioVerified.set(g, NONE),
    sessions' = clearViaGh(sessions, g),
    cookieAuthority' = cookieAuthority,
    pending' = pending,
    ghost' = { ...ghost, removedGhs: ghost.removedGhs.union(Set(g)) },
  }

  /// Forget the account: every GitHub account, every session of that DID
  /// and any pending authorization of hers go in one step.
  action forget(slot: str): bool = all {
    sessions.get(slot).authority == "atproto",
    val d = sessions.get(slot).owner
    val gone = ghsOf(oauthLink, d).union(ghsOf(bioVerified, d))
    all {
      oauthLink' = Ghs.mapBy(g => if (gone.contains(g)) NONE else oauthLink.get(g)),
      bioVerified' = Ghs.mapBy(g => if (gone.contains(g)) NONE else bioVerified.get(g)),
      sessions' = gone.fold(clearOwner(sessions, d), (ss, g) => clearViaGh(ss, g)),
      pending' = if (pending.owner == d) NO_PENDING else pending,
      cookieAuthority' = cookieAuthority,
      ghost' = { ...ghost, removedGhs: ghost.removedGhs.union(gone) },
    },
  }

  /// Sign out, or a session reaching the end of its life.
  action endSession(slot: str): bool = all {
    sessions.get(slot).authority != NONE,
    sessions' = sessions.set(slot, EMPTY),
    oauthLink' = oauthLink,
    bioVerified' = bioVerified,
    cookieAuthority' = cookieAuthority,
    pending' = pending,
    ghost' = ghost,
  }

  action init: bool = all {
    oauthLink' = Ghs.mapBy(g => NONE),
    bioVerified' = Ghs.mapBy(g => NONE),
    sessions' = Slots.mapBy(s => EMPTY),
    pending' = NO_PENDING,
    cookieAuthority' = Cookies.mapBy(c => NONE),
    ghost' = NO_GHOST,
  }

  action step: bool = any {
    nondet d = Dids.oneOf(); nondet s = Slots.oneOf(); nondet b = Browsers.oneOf();
      atprotoSignIn(d, s, b),
    nondet s = Slots.oneOf(); startConnect(s),
    nondet b = Browsers.oneOf(); startSignIn(b),
    nondet g = Ghs.oneOf(); nondet b = Browsers.oneOf(); connectCallback(g, b),
    nondet g = Ghs.oneOf(); nondet b = Browsers.oneOf(); connectCallbackRefused(g, b),
    nondet g = Ghs.oneOf(); nondet b = Browsers.oneOf(); nondet s = Slots.oneOf();
      githubSignInCallback(g, b, s),
    nondet g = Ghs.oneOf(); nondet b = Browsers.oneOf(); githubSignInRefused(g, b),
    nondet b = Browsers.oneOf(); callbackFromAnotherBrowser(b),
    nondet g = Ghs.oneOf(); nondet s = Slots.oneOf(); bioVerify(g, s),
    nondet s = Slots.oneOf(); nondet f = Slots.oneOf(); stepUp(s, f),
    nondet s = Slots.oneOf(); nondet g = Ghs.oneOf(); publish(s, g),
    nondet s = Slots.oneOf(); publishRefused(s),
    nondet s = Slots.oneOf(); nondet g = Ghs.oneOf(); removeAccount(s, g),
    nondet s = Slots.oneOf(); forget(s),
    nondet s = Slots.oneOf(); endSession(s),
  }

  // ----------------------------------------------------------- invariants

  /// P4: nothing a session opened with GitHub reaches the PDS.
  val noPdsWriteWithoutAtprotoAuthority: bool =
    ghost.writeAuthorities.subseteq(Set("atproto"))

  /// P2 and P5: a live GitHub-authority session belongs to exactly the DID
  /// its opening GitHub account is OAuth-linked to, NOW.
  val githubSessionOwnerIsItsLinkedDid: bool =
    Slots.forall(s =>
      sessions.get(s).authority != "github"
        or oauthLink.get(sessions.get(s).viaGh) == sessions.get(s).owner)

  /// One owner per GitHub id, across both proof sources.
  val oneOwnerPerClaimedGithubId: bool =
    Ghs.forall(g => or {
      oauthLink.get(g) == NONE,
      bioVerified.get(g) == NONE,
      oauthLink.get(g) == bioVerified.get(g),
    })

  /// P5: a GitHub account a removal or a forget took away, and that has
  /// not been connected again since, holds no live session.
  val removedAccountHasNoLiveSession: bool =
    ghost.removedGhs.forall(g => Slots.forall(s => sessions.get(s).viaGh != g))

  /// Only ATProto authority ever creates a proof of a GitHub account.
  val linksOnlyFromAtprotoAuthority: bool =
    ghost.linkAuthorities.subseteq(Set("atproto"))

  /// A connect return never signs anyone in; a sign-in return never links.
  val purposeDecidesTheOutcome: bool =
    not(ghost.connectCreatedSession) and not(ghost.signinCreatedLink)

  /// Login CSRF: a return spent in a browser the state was not bound to.
  val noCallbackFromAnotherBrowser: bool = not(ghost.crossBrowserAccepted)

  /// Session fixation: a cookie keeps the authority it was minted with;
  /// a step-up mints a new one.
  val everyCookieKeepsOneAuthority: bool =
    Slots.forall(s => or {
      sessions.get(s).authority == NONE,
      cookieAuthority.get(sessions.get(s).cookie) == sessions.get(s).authority,
    })

  // -------------------------------------------------- witnesses (refuted)

  /// Counterexample = P2 is reachable: a GitHub sign-in opens a session.
  val githubSignInIsImpossible: bool =
    Slots.forall(s => sessions.get(s).authority != "github")

  /// Counterexample = P4's good path is reachable: a GitHub session steps
  /// up and then publishes.
  val publishAfterStepUpIsImpossible: bool = not(ghost.wroteAfterStepUp)

  /// Counterexample = P1 is reachable: a publish passes the ownership gate
  /// on the OAuth proof alone, with nothing in the bio.
  val oauthProofPublishIsImpossible: bool = or {
    ghost.writeAuthorities == Set(),
    Ghs.exists(g => bioVerified.get(g) != NONE),
  }
}
