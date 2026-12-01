// The two-source GitHub -> DID proof check as a bounded protocol.
// Authority: docs/product/architecture/ADR-ADR-002.md (the nwdes-owned ADR
// series; its bare key ADR-002 is NOT docs/adrs/ADR-002, which is the
// DID-derived-key ADR). Cite this model by its own path.
//
// Replay, from a copy outside the repository:
//   quint typecheck github_social_accounts_proof.qnt
//   quint verify  github_social_accounts_proof.qnt --invariant=<INV> --max-steps=12
//   quint run     github_social_accounts_proof.qnt --invariant=<WITNESS> \
//                 --max-steps=12 --max-samples=20000
// where INV is one of proofRequiresEvidence, failClosedRecordsNothing,
// githubBudget, resolutionBudget, recordedIffDecided, and WITNESS is one of
// noBioVerificationIsImpossible, bioFallbackIsImpossible,
// differentDidRefusalIsImpossible, whose counterexamples ARE the witnesses.
//
// The protocol: the bio token first (free, it arrives with the account read)
// then, only if the bio does not prove it, the profile's Bluesky social-accounts links
// (one extra GitHub read; DID-form links compared free, handle-form links
// resolved through public atproto resolution, at most LINK_LIMIT of them).
//
// NOT covered: which URL strings parse to which link form (a pure total
// function, checked by property tests), `account_not_found` and the
// login/id two-read rename resolution (unchanged ADR-085 §4), wall-clock
// time, throughput.
//
// ghosts: sawSignerNamed / sawOtherNamed / sawHandleGone record what the
// check actually observed, so a verdict can be held against its evidence.
// Each ghost is a function of the OBSERVATION alone (the bio state, the
// link forms, the resolver answer), never of the branch the decision took:
// a ghost set inside the verifying branch would witness the decision
// instead of its evidence, and `proofRequiresEvidence` would be vacuous.
module github_social_accounts_proof {
  /// Bluesky profile links one check resolves at most (Decision 7).
  pure val LINK_LIMIT: int = 4

  /// `n` capped at LINK_LIMIT.
  pure def atMostLimit(n: int): int = if (n < LINK_LIMIT) n else LINK_LIMIT

  pure val bioStates = Set("names_signer", "names_other", "no_did", "absent")

  // --- the world this one check runs against (fixed at init) ---------------
  var bio: str
  /// A bsky.app profile link in DID form naming the signer's DID.
  var didFormNamesSigner: bool
  /// A bsky.app profile link in DID form naming some other DID.
  var didFormNamesOther: bool
  /// bsky.app profile links in handle form (each needs one resolution).
  var handleLinks: int
  var accountReadFails: bool
  var socialReadFails: bool
  var resolverFails: bool

  // --- what the check did -------------------------------------------------
  var phase: str
  var verdict: str
  var source: str
  var recorded: bool
  var unreadable: bool
  var extraGithubReads: int
  var atprotoReads: int
  var handlesLeft: int
  var sawSignerNamed: bool
  var sawOtherNamed: bool
  var sawHandleGone: bool

  action worldUnchanged = all {
    bio' = bio,
    didFormNamesSigner' = didFormNamesSigner,
    didFormNamesOther' = didFormNamesOther,
    handleLinks' = handleLinks,
    accountReadFails' = accountReadFails,
    socialReadFails' = socialReadFails,
    resolverFails' = resolverFails,
  }

  action ghostsUnchanged = all {
    sawSignerNamed' = sawSignerNamed,
    sawOtherNamed' = sawOtherNamed,
    sawHandleGone' = sawHandleGone,
  }

  action init = {
    nondet b = oneOf(bioStates)
    nondet dSigner = oneOf(Set(false, true))
    nondet dOther = oneOf(Set(false, true))
    nondet handles = oneOf(0.to(LINK_LIMIT + 1))
    nondet accountFails = oneOf(Set(false, true))
    nondet socialFails = oneOf(Set(false, true))
    nondet resolverDown = oneOf(Set(false, true))
    all {
      bio' = b,
      didFormNamesSigner' = dSigner,
      didFormNamesOther' = dOther,
      handleLinks' = handles,
      accountReadFails' = accountFails,
      socialReadFails' = socialFails,
      resolverFails' = resolverDown,
      phase' = "start",
      verdict' = "none",
      source' = "none",
      recorded' = false,
      unreadable' = false,
      extraGithubReads' = 0,
      atprotoReads' = 0,
      handlesLeft' = 0,
      sawSignerNamed' = false,
      sawOtherNamed' = false,
      sawHandleGone' = false,
    }
  }

  /// The account read failed: nothing is decided and nothing is recorded.
  action accountUnreadable = all {
    phase == "start",
    accountReadFails,
    phase' = "done",
    unreadable' = true,
    verdict' = verdict,
    source' = source,
    recorded' = recorded,
    extraGithubReads' = extraGithubReads,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    worldUnchanged,
    ghostsUnchanged,
  }

  /// The bio is the cheapest source: it arrives with the account read.
  action bioProves = all {
    phase == "start",
    not(accountReadFails),
    bio == "names_signer",
    phase' = "done",
    verdict' = "verified",
    source' = "bio",
    recorded' = true,
    unreadable' = false,
    extraGithubReads' = extraGithubReads,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    sawSignerNamed' = (sawSignerNamed or bio == "names_signer"),
    sawOtherNamed' = sawOtherNamed,
    sawHandleGone' = sawHandleGone,
    worldUnchanged,
  }

  /// The bio does not prove it: ask for the profile's social accounts.
  action bioDoesNotProve = all {
    phase == "start",
    not(accountReadFails),
    bio != "names_signer",
    phase' = "social",
    verdict' = verdict,
    source' = source,
    recorded' = recorded,
    unreadable' = unreadable,
    extraGithubReads' = extraGithubReads,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    worldUnchanged,
    ghostsUnchanged,
  }

  /// The social-accounts read failed: nothing decided, nothing recorded.
  action socialUnreadable = all {
    phase == "social",
    socialReadFails,
    phase' = "done",
    unreadable' = true,
    verdict' = verdict,
    source' = source,
    recorded' = recorded,
    extraGithubReads' = extraGithubReads + 1,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    worldUnchanged,
    ghostsUnchanged,
  }

  /// One extra GitHub read. A DID-form link naming the signer proves it with
  /// no resolution at all; otherwise the handle-form links are queued, at
  /// most LINK_LIMIT of them.
  action readSocialAccounts = all {
    phase == "social",
    not(socialReadFails),
    extraGithubReads' = extraGithubReads + 1,
    atprotoReads' = atprotoReads,
    unreadable' = unreadable,
    worldUnchanged,
    if (didFormNamesSigner) all {
      phase' = "done",
      verdict' = "verified",
      source' = "social_accounts",
      recorded' = true,
      handlesLeft' = 0,
      sawSignerNamed' = (sawSignerNamed or didFormNamesSigner),
      sawOtherNamed' = sawOtherNamed,
      sawHandleGone' = sawHandleGone,
    } else all {
      phase' = "handles",
      verdict' = verdict,
      source' = source,
      recorded' = recorded,
      handlesLeft' = atMostLimit(handleLinks),
      sawSignerNamed' = (sawSignerNamed or didFormNamesSigner),
      sawOtherNamed' = didFormNamesOther,
      sawHandleGone' = sawHandleGone,
    },
  }

  /// The resolver is down while a handle still had to be resolved: nothing
  /// is decided and nothing is recorded (fail closed).
  action resolutionUnavailable = all {
    phase == "handles",
    handlesLeft > 0,
    resolverFails,
    phase' = "done",
    unreadable' = true,
    verdict' = verdict,
    source' = source,
    recorded' = recorded,
    extraGithubReads' = extraGithubReads,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    worldUnchanged,
    ghostsUnchanged,
  }

  /// Resolve one handle-form link: it answers with the signer's DID, with
  /// another DID, or with no account at all.
  action resolveOneHandle = all {
    phase == "handles",
    handlesLeft > 0,
    not(resolverFails),
    atprotoReads' = atprotoReads + 1,
    extraGithubReads' = extraGithubReads,
    unreadable' = unreadable,
    worldUnchanged,
    nondet answer = oneOf(Set("signer", "other", "gone"))
    if (answer == "signer") all {
      phase' = "done",
      verdict' = "verified",
      source' = "social_accounts",
      recorded' = true,
      handlesLeft' = handlesLeft - 1,
      sawSignerNamed' = (sawSignerNamed or answer == "signer"),
      sawOtherNamed' = sawOtherNamed,
      sawHandleGone' = sawHandleGone,
    } else all {
      phase' = "handles",
      verdict' = verdict,
      source' = source,
      recorded' = recorded,
      handlesLeft' = handlesLeft - 1,
      sawSignerNamed' = (sawSignerNamed or answer == "signer"),
      sawOtherNamed' = (sawOtherNamed or answer == "other"),
      sawHandleGone' = (sawHandleGone or answer == "gone"),
    },
  }

  /// Every link the check looks at is exhausted and none proved the DID:
  /// the refusal names what was found.
  action refuse = all {
    phase == "handles",
    handlesLeft == 0,
    phase' = "done",
    recorded' = true,
    unreadable' = false,
    source' = "social_accounts",
    extraGithubReads' = extraGithubReads,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    worldUnchanged,
    ghostsUnchanged,
    verdict' =
      if (sawOtherNamed) "link_different_did"
      else if (sawHandleGone) "handle_unresolved"
      else "link_absent",
  }

  action stutter = all {
    phase == "done",
    phase' = phase,
    verdict' = verdict,
    source' = source,
    recorded' = recorded,
    unreadable' = unreadable,
    extraGithubReads' = extraGithubReads,
    atprotoReads' = atprotoReads,
    handlesLeft' = handlesLeft,
    worldUnchanged,
    ghostsUnchanged,
  }

  action step = any {
    accountUnreadable,
    bioProves,
    bioDoesNotProve,
    socialUnreadable,
    readSocialAccounts,
    resolutionUnavailable,
    resolveOneHandle,
    refuse,
    stutter,
  }

  // --- invariants ---------------------------------------------------------

  /// I1: a verified verdict always names a source that actually named the
  /// signer's DID on this check. No proof, no verification.
  val proofRequiresEvidence =
    verdict == "verified" implies and {
      sawSignerNamed,
      or {
        source == "bio" and bio == "names_signer",
        source == "social_accounts",
      },
    }

  /// I2: an unreadable source records nothing and decides nothing
  /// (fail closed, ADR-085 Sec 4).
  val failClosedRecordsNothing =
    unreadable implies and { verdict == "none", not(recorded) }

  /// I3: the social-accounts source costs at most one extra GitHub read, and
  /// none at all when the bio already proved the DID.
  val githubBudget = and {
    extraGithubReads <= 1,
    (source == "bio") implies extraGithubReads == 0,
  }

  /// I4: at most LINK_LIMIT handle resolutions per check, and none when the
  /// bio or a DID-form link already proved the DID.
  val resolutionBudget = and {
    atprotoReads <= LINK_LIMIT,
    (source == "bio") implies atprotoReads == 0,
    (source == "social_accounts" and didFormNamesSigner) implies atprotoReads == 0,
  }

  /// I5: a recorded check has a verdict, and a verdict was recorded.
  val recordedIffDecided = recorded iff verdict != "none"

  // --- witnesses (reachability, run only) --------------------------------

  /// P1: a profile whose bio holds no DID at all still verifies through the
  /// social-accounts link. `quint run --invariant=noBioVerificationIsImpossible`
  /// must find a counterexample: that counterexample IS the witness.
  val noBioVerificationIsImpossible =
    not(and {
      verdict == "verified",
      source == "social_accounts",
      bio != "names_signer",
    })

  /// P2: the bio fallback still verifies, at zero extra cost.
  val bioFallbackIsImpossible =
    not(and { verdict == "verified", source == "bio", extraGithubReads == 0 })

  /// P3: a refusal naming a different DID is reachable.
  val differentDidRefusalIsImpossible = verdict != "link_different_did"
}
