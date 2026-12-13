// Formal state-and-algebra model for ADR-093:
//   - Slice 1: Expanded public GitHub repo/person harvester
//   - Slice 2: Live verified public GitHub card on GET /@{handle}
//
// Runtime symbol mapping (atom -> Rust symbol):
//   - repoHarvests       -> adapter_github::harvest_repo + scraper_domain::detect_signals + derive_candidates
//   - seededPhilosophies -> lexicon::philosophy::seeds() / resolve()
//   - candidates         -> Vec<ports::CandidateClaim>
//   - profileOutcome     -> review_domain::views::GithubProfileCard (NotLinked | Verified | Unavailable)
//   - claimAuthority     -> review_domain::views::ClaimAuthority (OwnerVerified | UnverifiedByOwner | Indeterminate)
//   - cardLinks          -> review_domain::views::VerifiedGithubCard::{blog, social_accounts}
//   - pdsWrites          -> must remain 0 (no org.openlore.profile write; I-BRA-5)
//   - reviewStoreReads   -> must remain 0 on GET /@{handle} (I-BRA-5)
//   - requestsUsed       -> bounded per-repo / per-profile GitHub HTTP requests
//
// Out of scope (model-only limits): wall-clock latency, HTTP retry backoff,
// exact GitHub JSON wire parsing, and HTML escaping (covered by maud + unit tests).

module github_harvester_and_profile_card {
  type PhilosophyId = str
  type Scheme = str
  type AuthorityState = str // "OwnerVerified" | "UnverifiedByOwner" | "Indeterminate" | "None"
  type CardState = str      // "NotLinked" | "Verified" | "Unavailable"

  type Candidate = {
    subject: str,
    object: PhilosophyId,
    confidenceBp: int,
    hasPublicEvidence: bool,
    signalCount: int,
  }

  type HarvestOutcome = {
    repo: str,
    truncatedTree: bool,
    requests: int,
    emittedFromAbsentPath: bool,
  }

  pure val SEEDED_PHILOSOPHIES: Set[PhilosophyId] = Set(
    "dependency-pinning",
    "documentation-first",
    "test-driven",
    "semantic-versioning",
    "memory-safety",
    "type-safety",
    "infrastructure-as-code",
    "reproducible-builds",
    "devsecops",
    "api-first",
    "behavior-driven-development",
    "local-first"
  )

  pure val ALL_TOPICS: Set[PhilosophyId] = SEEDED_PHILOSOPHIES.union(Set("unknown-meme", "random-tag"))
  pure val ALLOWED_SCHEMES: Set[Scheme] = Set("https", "http")
  pure val ALL_SCHEMES: Set[Scheme] = Set("https", "http", "javascript", "data", "file")
  pure val MAX_REPO_REQUESTS: int = 7
  pure val MAX_PROFILE_EXTRA_REQUESTS: int = 3
  pure val DEFAULT_CONFIDENCE_BP: int = 2500

  var candidates: Set[Candidate]
  var harvests: Set[HarvestOutcome]
  var claimAuthority: AuthorityState
  var cardState: CardState
  var cardLinkSchemes: Set[Scheme]
  var profileClaimsRendered: bool
  var pdsWrites: int
  var reviewStoreReads: int
  var profileExtraRequests: int

  pure def sanitizeSchemes(raw: Set[Scheme]): Set[Scheme] =
    raw.filter(s => ALLOWED_SCHEMES.contains(s))

  action init = all {
    candidates' = Set(),
    harvests' = Set(),
    claimAuthority' = "None",
    cardState' = "NotLinked",
    cardLinkSchemes' = Set(),
    profileClaimsRendered' = false,
    pdsWrites' = 0,
    reviewStoreReads' = 0,
    profileExtraRequests' = 0,
  }

  // Slice 1: Harvest a public repo using consolidated tree + community + languages + topics.
  // Topics are filtered through lexicon::philosophy::resolve (SEEDED_PHILOSOPHIES).
  // Confidence is always stamped at DEFAULT_CONFIDENCE_BP (2500 = 0.25).
  action harvestRepo = {
    nondet topic = oneOf(ALL_TOPICS)
    nondet truncated = oneOf(Set(true, false))
    nondet hasLanguageSignal = oneOf(Set(true, false))
    nondet hasTreeSignal = oneOf(Set(true, false))
    val reqs = 6 // /repos + /git/trees + /readme + /tags + /community/profile + /languages (contributors is 7th)
    val topicCandidates =
      if (SEEDED_PHILOSOPHIES.contains(topic))
        Set({
          subject: "github:owner/repo",
          object: topic,
          confidenceBp: DEFAULT_CONFIDENCE_BP,
          hasPublicEvidence: true,
          signalCount: 1,
        })
      else
        Set()
    val langCandidates =
      if (hasLanguageSignal)
        Set({
          subject: "github:owner/repo",
          object: "type-safety",
          confidenceBp: DEFAULT_CONFIDENCE_BP,
          hasPublicEvidence: true,
          signalCount: 1,
        })
      else
        Set()
    val treeCandidates =
      if (hasTreeSignal)
        Set({
          subject: "github:owner/repo",
          object: "infrastructure-as-code",
          confidenceBp: DEFAULT_CONFIDENCE_BP,
          hasPublicEvidence: true,
          signalCount: 1,
        })
      else
        Set()
    val outcome: HarvestOutcome = {
      repo: "owner/repo",
      truncatedTree: truncated,
      requests: reqs + 1, // +1 for /contributors => 7 total
      emittedFromAbsentPath: false,
    }
    all {
      candidates' = candidates.union(topicCandidates).union(langCandidates).union(treeCandidates),
      harvests' = harvests.union(Set(outcome)),
      claimAuthority' = claimAuthority,
      cardState' = cardState,
      cardLinkSchemes' = cardLinkSchemes,
      profileClaimsRendered' = profileClaimsRendered,
      pdsWrites' = pdsWrites,
      reviewStoreReads' = reviewStoreReads,
      profileExtraRequests' = profileExtraRequests,
    }
  }

  // Slice 2: Render GET /@{handle} with live GitHub verification and optional verified card.
  // Never writes to PDS and never reads review-store (I-BRA-5).
  action renderPublicProfile = {
    nondet auth = oneOf(Set("OwnerVerified", "UnverifiedByOwner", "Indeterminate", "None"))
    nondet rawScheme = oneOf(ALL_SCHEMES)
    nondet extraCallsOk = oneOf(Set(true, false))
    val nextCard: CardState =
      if (auth == "OwnerVerified") "Verified"
      else if (auth == "Indeterminate") "Unavailable"
      else "NotLinked"
    val nextSchemes: Set[Scheme] =
      if (nextCard == "Verified" and extraCallsOk) sanitizeSchemes(Set(rawScheme))
      else Set()
    val nextExtraReqs: int =
      if (auth == "OwnerVerified") 2 // social_accounts (if not cached) + orgs
      else 0
    all {
      candidates' = candidates,
      harvests' = harvests,
      claimAuthority' = auth,
      cardState' = nextCard,
      cardLinkSchemes' = nextSchemes,
      profileClaimsRendered' = true,
      pdsWrites' = pdsWrites,
      reviewStoreReads' = reviewStoreReads,
      profileExtraRequests' = nextExtraReqs,
    }
  }

  action step = any {
    harvestRepo,
    renderPublicProfile,
  }

  // =========================================================================
  // Safety invariants
  // =========================================================================

  // INV-1 (KPI-PV-6): Every derived candidate references a seeded philosophy.
  val everyCandidateIsSeeded: bool =
    candidates.forall(c => SEEDED_PHILOSOPHIES.contains(c.object))

  // INV-2 (I-SCR-3 / I-SCR-4): Every candidate has default 0.25 confidence and public evidence.
  val everyCandidateIsAuditableAndUninflated: bool =
    candidates.forall(c =>
      c.confidenceBp == DEFAULT_CONFIDENCE_BP
        and c.hasPublicEvidence
        and c.signalCount >= 1
    )

  // INV-3 (Budget & truncation honesty): Harvest stays <= 7 requests and never fabricates absent paths.
  val harvestIsBoundedAndHonest: bool =
    harvests.forall(h => h.requests <= MAX_REPO_REQUESTS and not(h.emittedFromAbsentPath))

  // INV-4 (ADR-085 / ADR-089): Verified GitHub card only appears when authority is OwnerVerified.
  val verifiedCardRequiresOwnerVerification: bool =
    (cardState == "Verified") implies (claimAuthority == "OwnerVerified")

  // INV-5 (XSS/URL safety): Rendered card links use only http/https schemes.
  val cardLinksUseSafeSchemesOnly: bool =
    cardLinkSchemes.forall(s => ALLOWED_SCHEMES.contains(s))

  // INV-6 (I-BRA-5): Public profile never writes to PDS, never reads review-store, and stays bounded.
  val publicProfilePreservesIBra5AndBudget: bool =
    pdsWrites == 0 and reviewStoreReads == 0 and profileExtraRequests <= MAX_PROFILE_EXTRA_REQUESTS

  // =========================================================================
  // Reachability witnesses (must be REFUTED to prove inhabitation)
  // =========================================================================

  val enrichedCandidateIsImpossible: bool =
    not(candidates.exists(c => c.object == "infrastructure-as-code" or c.object == "type-safety"))

  val verifiedProfileCardIsImpossible: bool =
    not(profileClaimsRendered and cardState == "Verified" and cardLinkSchemes.contains("https"))
}
