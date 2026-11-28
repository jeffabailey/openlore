// Formal specification for OpenLore Bluesky Philosophy Labeler (J-010 Request 2)
// Pure state machine over ADR-071 self-attested claims, soft-retractions,
// signed v1 label materialization, uriPatterns filtering, keyset cursor
// pagination, and fail-closed query validation.
module philosophy_labeler {

  type ClaimRec = {
    id: int,
    author: str,
    repo: str,
    provenance: str,
    labelVal: str,
    isRetraction: bool,
    retractsId: int
  }

  type LabelRec = {
    uri: str,
    labelVal: str,
    neg: bool,
    signed: bool
  }

  type PairKey = {
    uri: str,
    labelVal: str
  }

  // Finite bounded domain for exhaustive checking
  pure val DIDS: Set[str] = Set("did:plc:alex", "did:plc:eve", "did:plc:sam")
  pure val VALS: Set[str] = Set("local-first", "memory-safety")
  pure val PATTERNS: Set[str] = Set("*", "did:plc:sam", "did:plc:alex", "did:plc:s*")

  // Deterministic total ordering over (uri, labelVal) keys (lexicographic rank)
  pure def uriRank(u: str): int =
    if (u == "did:plc:alex") 1
    else if (u == "did:plc:eve") 2
    else 3

  pure def valRank(v: str): int =
    if (v == "local-first") 1 else 2

  pure def pairRank(p: PairKey): int =
    uriRank(p.uri) * 10 + valRank(p.labelVal)

  pure def labelRank(l: LabelRec): int =
    uriRank(l.uri) * 10 + valRank(l.labelVal)

  pure def matchesPattern(uri: str, pat: str): bool =
    if (pat == "*") true
    else if (pat == "did:plc:s*") uri == "did:plc:sam"
    else uri == pat

  // ADR-071 eligibility: self-attested, author == repo, non-retraction assertion
  pure def isEligibleSelfAttested(c: ClaimRec): bool =
    c.provenance == "self-attested" and c.author == c.repo and not(c.isRetraction)

  // Same-author self-attested soft-retraction targeting claim c
  pure def isSelfRetracted(c: ClaimRec, allClaims: Set[ClaimRec]): bool =
    allClaims.exists(r =>
      r.isRetraction
      and r.provenance == "self-attested"
      and r.author == r.repo
      and r.author == c.author
      and r.retractsId == c.id
    )

  pure def activeSelfClaimsFor(u: str, v: str, allClaims: Set[ClaimRec]): Set[ClaimRec] =
    allClaims.filter(c =>
      isEligibleSelfAttested(c)
      and c.author == u
      and c.labelVal == v
      and not(isSelfRetracted(c, allClaims))
    )

  pure def allSelfClaimsFor(u: str, v: str, allClaims: Set[ClaimRec]): Set[ClaimRec] =
    allClaims.filter(c =>
      isEligibleSelfAttested(c)
      and c.author == u
      and c.labelVal == v
    )

  // Pure label materialization: per-(uri, labelVal) state machine
  pure def materializeLabels(allClaims: Set[ClaimRec]): Set[LabelRec] =
    tuples(DIDS, VALS)
      .filter(pair => allSelfClaimsFor(pair._1, pair._2, allClaims).size() > 0)
      .map(pair => {
        val u = pair._1
        val v = pair._2
        val active = activeSelfClaimsFor(u, v, allClaims)
        if (active.size() > 0)
          { uri: u, labelVal: v, neg: false, signed: true }
        else
          { uri: u, labelVal: v, neg: true, signed: true }
      })

  // Ordered canonical list of all matching labels in (uri ASC, labelVal ASC) order
  pure def orderedKeys: List[PairKey] = [
    { uri: "did:plc:alex", labelVal: "local-first" },
    { uri: "did:plc:alex", labelVal: "memory-safety" },
    { uri: "did:plc:eve",  labelVal: "local-first" },
    { uri: "did:plc:eve",  labelVal: "memory-safety" },
    { uri: "did:plc:sam",  labelVal: "local-first" },
    { uri: "did:plc:sam",  labelVal: "memory-safety" }
  ]

  pure def orderedMatching(labels: Set[LabelRec], pat: str, afterRank: int): List[LabelRec] =
    orderedKeys.foldl([], (acc, k) => {
      val found = labels.filter(l => l.uri == k.uri and l.labelVal == k.labelVal)
      if (found.size() > 0 and matchesPattern(k.uri, pat) and pairRank(k) > afterRank)
        acc.append(found.fold({ uri: k.uri, labelVal: k.labelVal, neg: false, signed: true }, (_, x) => x))
      else
        acc
    })

  pure def takeN(xs: List[LabelRec], n: int): List[LabelRec] =
    if (xs.length() <= n) xs else xs.slice(0, n)

  // State variables
  var claims: Set[ClaimRec]
  var nextClaimId: int
  var emittedLabels: Set[LabelRec]
  var lastQueryOk: bool
  var lastPage: List[LabelRec]
  var lastLimit: int
  var lastCursorRank: int   // 0 = omitted / None
  var activePattern: str
  var walkedKeys: Set[PairKey]
  var pagesWalked: int
  var walkDuplicate: bool
  var walkComplete: bool

  action init = all {
    claims' = Set(),
    nextClaimId' = 1,
    emittedLabels' = Set(),
    lastQueryOk' = true,
    lastPage' = [],
    lastLimit' = 1,
    lastCursorRank' = 0,
    activePattern' = "*",
    walkedKeys' = Set(),
    pagesWalked' = 0,
    walkDuplicate' = false,
    walkComplete' = false
  }

  // Action 1: Ingest active ADR-071 self-attested philosophy claim
  action ingestSelfAttestedClaim = {
    nondet did = oneOf(DIDS)
    nondet v = oneOf(VALS)
    val c: ClaimRec = {
      id: nextClaimId,
      author: did,
      repo: did,
      provenance: "self-attested",
      labelVal: v,
      isRetraction: false,
      retractsId: 0
    }
    val nextClaims = claims.union(Set(c))
    all {
      nextClaimId <= 6,
      claims' = nextClaims,
      nextClaimId' = nextClaimId + 1,
      emittedLabels' = materializeLabels(nextClaims),
      lastQueryOk' = lastQueryOk,
      lastPage' = lastPage,
      lastLimit' = lastLimit,
      lastCursorRank' = 0,
      activePattern' = activePattern,
      walkedKeys' = Set(),
      pagesWalked' = 0,
      walkDuplicate' = false,
      walkComplete' = false
    }
  }

  // Action 2: Ingest third-party, CLI app-signed, or unpublished claim (must emit 0 labels)
  action ingestNonEligibleClaim = {
    nondet author = oneOf(DIDS)
    nondet repo = oneOf(DIDS)
    nondet prov = oneOf(Set("app-signed", "third-party", "unpublished"))
    nondet v = oneOf(VALS)
    val c: ClaimRec = {
      id: nextClaimId,
      author: author,
      repo: repo,
      provenance: prov,
      labelVal: v,
      isRetraction: false,
      retractsId: 0
    }
    val nextClaims = claims.union(Set(c))
    all {
      nextClaimId <= 6,
      claims' = nextClaims,
      nextClaimId' = nextClaimId + 1,
      emittedLabels' = materializeLabels(nextClaims),
      lastQueryOk' = lastQueryOk,
      lastPage' = lastPage,
      lastLimit' = lastLimit,
      lastCursorRank' = lastCursorRank,
      activePattern' = activePattern,
      walkedKeys' = walkedKeys,
      pagesWalked' = pagesWalked,
      walkDuplicate' = walkDuplicate,
      walkComplete' = walkComplete
    }
  }

  // Action 3: Same-author self-attested soft-retraction
  action ingestSelfRetraction = {
    val eligible = claims.filter(c => isEligibleSelfAttested(c) and not(isSelfRetracted(c, claims)))
    all {
      eligible.size() > 0,
      nextClaimId <= 8,
      nondet target = oneOf(eligible)
      val r: ClaimRec = {
        id: nextClaimId,
        author: target.author,
        repo: target.author,
        provenance: "self-attested",
        labelVal: target.labelVal,
        isRetraction: true,
        retractsId: target.id
      }
      val nextClaims = claims.union(Set(r))
      all {
        claims' = nextClaims,
        nextClaimId' = nextClaimId + 1,
        emittedLabels' = materializeLabels(nextClaims),
        lastQueryOk' = lastQueryOk,
        lastPage' = lastPage,
        lastLimit' = lastLimit,
        lastCursorRank' = 0,
        activePattern' = activePattern,
        walkedKeys' = Set(),
        pagesWalked' = 0,
        walkDuplicate' = false,
        walkComplete' = false
      }
    }
  }

  // Action 4: Different-author retraction attempt (no heckler's veto)
  action ingestThirdPartyRetraction = {
    val eligible = claims.filter(c => isEligibleSelfAttested(c))
    all {
      eligible.size() > 0,
      nextClaimId <= 8,
      nondet target = oneOf(eligible)
      nondet other = oneOf(DIDS.exclude(Set(target.author)))
      val r: ClaimRec = {
        id: nextClaimId,
        author: other,
        repo: other,
        provenance: "self-attested",
        labelVal: target.labelVal,
        isRetraction: true,
        retractsId: target.id
      }
      val nextClaims = claims.union(Set(r))
      all {
        claims' = nextClaims,
        nextClaimId' = nextClaimId + 1,
        emittedLabels' = materializeLabels(nextClaims),
        lastQueryOk' = lastQueryOk,
        lastPage' = lastPage,
        lastLimit' = lastLimit,
        lastCursorRank' = lastCursorRank,
        activePattern' = activePattern,
        walkedKeys' = walkedKeys,
        pagesWalked' = pagesWalked,
        walkDuplicate' = walkDuplicate,
        walkComplete' = walkComplete
      }
    }
  }

  // Action 5: Start a fresh valid queryLabels walk
  action queryValidStart = {
    nondet pat = oneOf(PATTERNS)
    nondet lim = oneOf(Set(1, 2))
    val allMatching = orderedMatching(emittedLabels, pat, 0)
    val page = takeN(allMatching, lim)
    val hasMore = allMatching.length() > lim
    val nextCursor = if (hasMore and page.length() > 0) labelRank(page[page.length() - 1]) else 0
    val pageKeys = page.foldl(Set(), (acc, l) => acc.union(Set({ uri: l.uri, labelVal: l.labelVal })))
    all {
      claims' = claims,
      nextClaimId' = nextClaimId,
      emittedLabels' = emittedLabels,
      lastQueryOk' = true,
      lastPage' = page,
      lastLimit' = lim,
      lastCursorRank' = nextCursor,
      activePattern' = pat,
      walkedKeys' = pageKeys,
      pagesWalked' = 1,
      walkDuplicate' = false,
      walkComplete' = not(hasMore)
    }
  }

  // Action 6: Continue an in-progress valid cursor walk
  action queryValidContinue = {
    val allMatching = orderedMatching(emittedLabels, activePattern, lastCursorRank)
    val page = takeN(allMatching, lastLimit)
    val hasMore = allMatching.length() > lastLimit
    val nextCursor = if (hasMore and page.length() > 0) labelRank(page[page.length() - 1]) else 0
    val pageKeys = page.foldl(Set(), (acc, l) => acc.union(Set({ uri: l.uri, labelVal: l.labelVal })))
    val dup = pageKeys.exists(k => walkedKeys.contains(k))
    all {
      lastQueryOk,
      lastCursorRank > 0,
      claims' = claims,
      nextClaimId' = nextClaimId,
      emittedLabels' = emittedLabels,
      lastQueryOk' = true,
      lastPage' = page,
      lastLimit' = lastLimit,
      lastCursorRank' = nextCursor,
      activePattern' = activePattern,
      walkedKeys' = walkedKeys.union(pageKeys),
      pagesWalked' = pagesWalked + 1,
      walkDuplicate' = (walkDuplicate or dup),
      walkComplete' = not(hasMore)
    }
  }

  // Action 7: Invalid queryLabels input (missing uriPatterns, malformed cursor, or bad limit)
  action queryInvalidRequest = all {
    claims' = claims,
    nextClaimId' = nextClaimId,
    emittedLabels' = emittedLabels,
    lastQueryOk' = false,
    lastPage' = [],
    lastLimit' = lastLimit,
    lastCursorRank' = 0,
    activePattern' = activePattern,
    walkedKeys' = walkedKeys,
    pagesWalked' = pagesWalked,
    walkDuplicate' = walkDuplicate,
    walkComplete' = false
  }

  action step = any {
    ingestSelfAttestedClaim,
    ingestNonEligibleClaim,
    ingestSelfRetraction,
    ingestThirdPartyRetraction,
    queryValidStart,
    queryValidContinue,
    queryInvalidRequest
  }

  // --- Safety, Trust, Ordering, Pagination, and Fail-Closed Invariants ---

  // INV-1: Only ADR-071 self-attested claims (author == repo) ever emit labels
  val invOnlySelfAttestedEmit: bool =
    emittedLabels.forall(l =>
      allSelfClaimsFor(l.uri, l.labelVal, claims).size() > 0
    )

  // INV-2: Positive label iff >= 1 active (non-self-retracted) self-attested claim
  val invPositiveIffActiveSelfAttested: bool =
    tuples(DIDS, VALS).forall(pair => {
      val u = pair._1
      val v = pair._2
      val hasPos = emittedLabels.exists(l => l.uri == u and l.labelVal == v and not(l.neg))
      val hasActive = activeSelfClaimsFor(u, v, claims).size() > 0
      hasPos == hasActive
    })

  // INV-3: Negation label iff >= 1 self-attested claim and ALL are same-author soft-retracted
  val invNegationIffAllSelfRetracted: bool =
    tuples(DIDS, VALS).forall(pair => {
      val u = pair._1
      val v = pair._2
      val hasNeg = emittedLabels.exists(l => l.uri == u and l.labelVal == v and l.neg)
      val total = allSelfClaimsFor(u, v, claims).size()
      val active = activeSelfClaimsFor(u, v, claims).size()
      hasNeg == (total > 0 and active == 0)
    })

  // INV-4: At most one label per (uri, labelVal), and every emitted label is signed
  val invSingleSignedLabelPerPair: bool =
    emittedLabels.forall(l => l.signed)
    and emittedLabels.forall(l1 =>
      emittedLabels.forall(l2 =>
        (l1.uri == l2.uri and l1.labelVal == l2.labelVal) implies l1.neg == l2.neg
      )
    )

  // INV-5: Valid pages are strictly ordered, bounded by limit, and duplicate-free across cursor walks
  val invDeterministicUniquePagination: bool =
    (not(lastQueryOk) or (
      lastPage.length() <= lastLimit
      and not(walkDuplicate)
      and lastPage.indices().forall(i =>
        lastPage.indices().forall(j =>
          (i < j) implies (labelRank(lastPage[i]) < labelRank(lastPage[j]))
        )
      )
    ))

  // INV-6: Invalid query inputs fail closed with zero labels and no cursor
  val invFailClosedOnInvalidQuery: bool =
    lastQueryOk or (lastPage.length() == 0 and lastCursorRank == 0)

  val invAll: bool = all {
    invOnlySelfAttestedEmit,
    invPositiveIffActiveSelfAttested,
    invNegationIffAllSelfRetracted,
    invSingleSignedLabelPerPair,
    invDeterministicUniquePagination,
    invFailClosedOnInvalidQuery
  }

  // --- Reachability Witnesses ---
  val witnessPositiveLabel: bool =
    emittedLabels.exists(l => l.uri == "did:plc:sam" and l.labelVal == "local-first" and not(l.neg) and l.signed)

  val witnessNonEligibleZeroLabels: bool =
    claims.exists(c => c.author == "did:plc:alex" and c.provenance != "self-attested")
    and not(emittedLabels.exists(l => l.uri == "did:plc:alex"))

  val witnessNegationOnRetraction: bool =
    emittedLabels.exists(l => l.uri == "did:plc:sam" and l.labelVal == "local-first" and l.neg and l.signed)

  val witnessPaginatedWalkComplete: bool =
    walkComplete and pagesWalked >= 2 and walkedKeys.size() >= 2 and lastCursorRank == 0 and not(walkDuplicate)

  val witnessInvalidQueryFailClosed: bool =
    not(lastQueryOk) and lastPage.length() == 0 and lastCursorRank == 0
}
