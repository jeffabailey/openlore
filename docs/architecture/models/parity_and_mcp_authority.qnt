// UI/CLI parity and authenticated MCP server write-authority model.
// Authority: docs/product/architecture/ADR-008.md, ADR-009.md, ADR-010.md.
//
// Replay, from a copy outside the repository:
//   quint typecheck parity_and_mcp_authority.qnt
//   quint run parity_and_mcp_authority.qnt --invariant=<INV> --max-steps=12 --max-samples=10000
// where INV is one of:
//   noWriteWithoutAtprotoAuthority, noWriteWithoutTakeOncePlan,
//   noSelfCounter, counterAlwaysHasReason,
//   noGithubPublishWithoutPermit, existingClaimsNeverOverwritten
// and WITNESS (refutation proves reachability) is one of:
//   webCounterIsImpossible, mcpTwoStepPublishIsImpossible.
//
// NOT covered: HTTP transport, CSRF token hashing, JSON-RPC framing,
// wall-clock duration (plan expiry is modelled nondeterministically),
// GitHub rate limits, and network latency.
module parity_and_mcp_authority {
  pure val Dids = Set("d1", "d2")
  pure val Tokens = Set("t1", "t2")
  pure val PlanIds = Set("p1", "p2", "p3")
  pure val Surfaces = Set("web", "mcp")
  pure val Authorities = Set("atproto", "github")
  pure val Digests = Set("dig1", "dig2")

  type Session = {
    owner: str,
    authority: str,
    surface: str,
  }

  type TargetClaim = {
    cid: str,
    author: str,
  }

  type StoredPlan = {
    owner: str,
    kind: str,
    targetCid: str,
    targetAuthor: str,
    digest: str,
    expired: bool,
    hasReason: bool,
    isGithubSubject: bool,
    hasPermit: bool,
  }

  type WriteObservation = {
    surface: str,
    authority: str,
    kind: str,
    writer: str,
    planExisted: bool,
    planOwner: str,
    planExpired: bool,
    digestMatched: bool,
    selfCounter: bool,
    reasonEmpty: bool,
    githubWithoutPermit: bool,
  }

  pure val SEEDED_CLAIMS: Set[TargetClaim] = Set(
    { cid: "c1", author: "d1" },
    { cid: "c2", author: "d2" }
  )

  var sessions: str -> Session
  var plans: str -> StoredPlan
  var pdsClaims: Set[TargetClaim]
  var ghostWrites: Set[WriteObservation]
  var nextCid: int

  action init = all {
    sessions' = Map(),
    plans' = Map(),
    pdsClaims' = SEEDED_CLAIMS,
    ghostWrites' = Set(),
    nextCid' = 3,
  }

  /// Open a web or MCP session with either ATProto or GitHub authority.
  action openSession(tok: str, did: str, auth: str, surf: str): bool = all {
    not(sessions.keys().contains(tok)),
    sessions' = sessions.put(tok, { owner: did, authority: auth, surface: surf }),
    plans' = plans,
    pdsClaims' = pdsClaims,
    ghostWrites' = ghostWrites,
    nextCid' = nextCid,
  }

  /// Revoke or sign out a session (immediate loss of write capability).
  action revokeSession(tok: str): bool = all {
    sessions.keys().contains(tok),
    sessions' = sessions.keys().exclude(Set(tok)).mapBy(k => sessions.get(k)),
    plans' = plans,
    pdsClaims' = pdsClaims,
    ghostWrites' = ghostWrites,
    nextCid' = nextCid,
  }

  /// Step 1 (Web or MCP): preview a counter-claim (validate_counter_claim).
  /// Refuses self-counter and empty reason before storing a take-once plan.
  action previewCounter(
    tok: str,
    pid: str,
    target: TargetClaim,
    hasReason: bool,
    dig: str
  ): bool = all {
    sessions.keys().contains(tok),
    not(plans.keys().contains(pid)),
    pdsClaims.contains(target),
    val s = sessions.get(tok)
    all {
      // validate_counter_claim: forbid self-counter and empty reason
      target.author != s.owner,
      hasReason,
      plans' = plans.put(pid, {
        owner: s.owner,
        kind: "counter",
        targetCid: target.cid,
        targetAuthor: target.author,
        digest: dig,
        expired: false,
        hasReason: hasReason,
        isGithubSubject: false,
        hasPermit: true,
      }),
      sessions' = sessions,
      pdsClaims' = pdsClaims,
      ghostWrites' = ghostWrites,
      nextCid' = nextCid,
    }
  }

  /// Step 1 (Web or MCP): preview a manual claim publish (publish_plan).
  /// For github: subjects, requires a fresh SigningPermit from may_sign.
  action previewManualPublish(
    tok: str,
    pid: str,
    isGithub: bool,
    hasPermit: bool,
    dig: str
  ): bool = all {
    sessions.keys().contains(tok),
    not(plans.keys().contains(pid)),
    val s = sessions.get(tok)
    all {
      // Owner-only signing gate: github: subjects require SigningPermit
      not(isGithub) or hasPermit,
      plans' = plans.put(pid, {
        owner: s.owner,
        kind: "publish",
        targetCid: "none",
        targetAuthor: "none",
        digest: dig,
        expired: false,
        hasReason: true,
        isGithubSubject: isGithub,
        hasPermit: hasPermit,
      }),
      sessions' = sessions,
      pdsClaims' = pdsClaims,
      ghostWrites' = ghostWrites,
      nextCid' = nextCid,
    }
  }

  /// Nondeterministic plan expiry (models 10-minute TTL passing).
  action expirePlan(pid: str): bool = all {
    plans.keys().contains(pid),
    val p = plans.get(pid)
    all {
      not(p.expired),
      plans' = plans.put(pid, { ...p, expired: true }),
      sessions' = sessions,
      pdsClaims' = pdsClaims,
      ghostWrites' = ghostWrites,
      nextCid' = nextCid,
    }
  }

  /// Step 2 (Web POST /counter/publish, /claims/publish, or MCP confirm_plan):
  /// Requires Atproto authority (PdsWriteWitness), consumes the take-once plan
  /// owned by the session DID, checks unexpired + digest match + fresh permit,
  /// and appends a new record to pdsClaims without overwriting existing claims.
  action confirmPlan(
    tok: str,
    pid: str,
    expectedDig: str,
    freshPermit: bool
  ): bool = all {
    sessions.keys().contains(tok),
    val s = sessions.get(tok)
    val existed = plans.keys().contains(pid)
    all {
      // Route / MCP gate + PdsWriteWitness: Atproto authority required
      s.authority == "atproto",
      existed,
      val p = plans.get(pid)
      all {
        // Owner-scoped take-once plan + expiry + digest binding
        p.owner == s.owner,
        not(p.expired),
        p.digest == expectedDig,
        // Confirm-time SigningPermit re-check for github: publish plans
        (p.kind != "publish" or not(p.isGithubSubject) or freshPermit),
        // Consume plan once
        plans' = plans.keys().exclude(Set(pid)).mapBy(k => plans.get(k)),
        // Append-only PDS write (never overwrites existing claims)
        pdsClaims' = pdsClaims.union(Set({ cid: "new", author: s.owner })),
        ghostWrites' = ghostWrites.union(Set({
          surface: s.surface,
          authority: s.authority,
          kind: p.kind,
          writer: s.owner,
          planExisted: existed,
          planOwner: p.owner,
          planExpired: p.expired,
          digestMatched: p.digest == expectedDig,
          selfCounter: p.kind == "counter" and p.targetAuthor == s.owner,
          reasonEmpty: p.kind == "counter" and not(p.hasReason),
          githubWithoutPermit: p.kind == "publish" and p.isGithubSubject and not(freshPermit),
        })),
        sessions' = sessions,
        nextCid' = nextCid + 1,
      }
    }
  }

  action step = any {
    nondet tok = oneOf(Tokens)
    nondet did = oneOf(Dids)
    nondet auth = oneOf(Authorities)
    nondet surf = oneOf(Surfaces)
    openSession(tok, did, auth, surf),

    nondet tok = oneOf(Tokens)
    revokeSession(tok),

    nondet tok = oneOf(Tokens)
    nondet pid = oneOf(PlanIds)
    nondet target = oneOf(pdsClaims)
    nondet hasReason = oneOf(Set(true, false))
    nondet dig = oneOf(Digests)
    previewCounter(tok, pid, target, hasReason, dig),

    nondet tok = oneOf(Tokens)
    nondet pid = oneOf(PlanIds)
    nondet isGithub = oneOf(Set(true, false))
    nondet hasPermit = oneOf(Set(true, false))
    nondet dig = oneOf(Digests)
    previewManualPublish(tok, pid, isGithub, hasPermit, dig),

    nondet pid = oneOf(PlanIds)
    expirePlan(pid),

    nondet tok = oneOf(Tokens)
    nondet pid = oneOf(PlanIds)
    nondet expectedDig = oneOf(Digests)
    nondet freshPermit = oneOf(Set(true, false))
    confirmPlan(tok, pid, expectedDig, freshPermit),
  }

  // --- Safety Invariants ---

  val noWriteWithoutAtprotoAuthority: bool =
    ghostWrites.forall(w => w.authority == "atproto")

  val noWriteWithoutTakeOncePlan: bool =
    ghostWrites.forall(w =>
      w.planExisted and w.planOwner == w.writer and not(w.planExpired) and w.digestMatched
    )

  val noSelfCounter: bool =
    ghostWrites.forall(w => not(w.selfCounter))

  val counterAlwaysHasReason: bool =
    ghostWrites.forall(w => not(w.reasonEmpty))

  val noGithubPublishWithoutPermit: bool =
    ghostWrites.forall(w => not(w.githubWithoutPermit))

  val existingClaimsNeverOverwritten: bool =
    SEEDED_CLAIMS.subseteq(pdsClaims)

  // --- Reachability Witnesses (counterexample proves valid path is inhabited) ---

  val webCounterIsImpossible: bool =
    not(ghostWrites.exists(w => w.surface == "web" and w.kind == "counter"))

  val mcpTwoStepPublishIsImpossible: bool =
    not(ghostWrites.exists(w => w.surface == "mcp" and w.kind == "publish"))
}
