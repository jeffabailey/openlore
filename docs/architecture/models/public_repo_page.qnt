// Public repo page (ADR-014): GET /repo/{owner}/{name}.
// One repo, one hour-long allowance of public scans, one cache entry.
// One tick is 7.5 minutes: TTL = 2 ticks (15 min), HOUR = 8 ticks.
// SCANS_PER_HOUR is 2 here (100 in the app); requests per scan is the real 14.
module public_repo_page {
  type Claim = { author: str, object: str }
  type Answer = str // "Complete" | "Gone" | "DetailsFailed" | "HarvestFailed" | "NotAsked"
  type Cached = { present: bool, at: int, inferred: Set[str], truth: Set[str] }
  type Budget = { remaining: int, resetAt: int }
  type Page = {
    state: str,         // "None" | "Found" | "NotFound" | "Busy" | "Unreachable"
    inferredState: str, // "Scanned" | "Unavailable" | "None"
    inferred: Set[str],
    truth: Set[str],    // ghost: GitHub's public signals when they were scanned
    claims: Set[Claim],
    liveClaims: Set[Claim], // ghost: claims not withdrawn when rendered
    scannedAt: int,
    renderedAt: int,
    answer: Answer,     // ghost: what GitHub answered to THIS scan
    asked: bool,        // ghost: this view asked GitHub
    spentBefore: int,   // ghost: scans spent in the hour before this view
    budgetBefore: Budget, // ghost: the last reading before this view
  }

  pure val TTL = 2
  pure val HOUR = 8
  pure val SCANS_PER_HOUR = 2
  pure val MAX_REQUESTS_PER_SCAN = 14
  pure val FLOOR = 300
  pure val PHILOSOPHIES = Set("test-driven", "memory-safety")
  pure val CLAIMS = Set(
    { author: "did:priya", object: "test-driven" },
    { author: "did:sam", object: "memory-safety" }
  )
  pure val EMPTY_CACHE: Cached = { present: false, at: 0, inferred: Set(), truth: Set() }

  var now: int
  var signals: Set[str]     // GitHub's public signals for the repo
  var pending: Set[str]     // an owner's PRIVATE suggestions (review-store)
  var withdrawn: Set[Claim] // claims their author retracted
  var scans: Set[{ at: int, n: int }]
  var budget: Budget
  var cache: Cached
  var page: Page

  def spentInHour(at: int): int = scans.filter(s => at - s.at < HOUR).size()

  // The floor holds scans back only until GitHub's own reset time.
  pure def floorAllows(b: Budget, at: int): bool = b.remaining >= FLOOR or at >= b.resetAt

  pure def cacheServes(c: Cached, at: int): bool = c.present and at - c.at < TTL

  action init = all {
    now' = 0,
    nondet s = PHILOSOPHIES.powerset().oneOf()
    signals' = s,
    pending' = Set(),
    withdrawn' = Set(),
    scans' = Set(),
    budget' = { remaining: 5000, resetAt: 0 },
    cache' = EMPTY_CACHE,
    page' = { state: "None", inferredState: "None", inferred: Set(), truth: Set(),
              claims: Set(), liveClaims: Set(), scannedAt: 0, renderedAt: 0,
              answer: "NotAsked", asked: false, spentBefore: 0,
              budgetBefore: { remaining: 5000, resetAt: 0 } },
  }

  action tick = all {
    now' = now + 1,
    signals' = signals, pending' = pending, withdrawn' = withdrawn,
    scans' = scans, budget' = budget, cache' = cache, page' = page,
  }

  // The world moves: GitHub's signals, a private scan, a retraction, and
  // other scans spending the shared token.
  action worldChanges = {
    nondet s = PHILOSOPHIES.powerset().oneOf()
    nondet p = PHILOSOPHIES.powerset().oneOf()
    nondet w = CLAIMS.powerset().oneOf()
    nondet left = Set(100, 299, 300, 5000).oneOf()
    all {
      signals' = s, pending' = p,
      withdrawn' = withdrawn.union(w),
      budget' = { remaining: left, resetAt: now + 2 },
      now' = now, scans' = scans, cache' = cache, page' = page,
    }
  }

  action openPage = {
    nondet answer = Set("Complete", "Gone", "DetailsFailed", "HarvestFailed").oneOf()
    val live = CLAIMS.exclude(withdrawn)
    val spent = spentInHour(now)
    val base: Page = {
      state: "Busy", inferredState: "None", inferred: Set(), truth: Set(),
      claims: live, liveClaims: CLAIMS.exclude(withdrawn), scannedAt: now, renderedAt: now,
      answer: "NotAsked", asked: false, spentBefore: spent, budgetBefore: budget,
    }
    val allowed = spent < SCANS_PER_HOUR and floorAllows(budget, now)
    all {
      now' = now, signals' = signals, pending' = pending,
      withdrawn' = withdrawn, budget' = budget,
      if (cacheServes(cache, now)) all {
        page' = { ...base, state: "Found", inferredState: "Scanned",
                  inferred: cache.inferred, truth: cache.truth, scannedAt: cache.at },
        scans' = scans, cache' = cache,
      } else if (not(allowed)) all {
        page' = base, scans' = scans, cache' = cache,
      } else {
        val asked = { ...base, asked: true, answer: answer, truth: signals }
        val complete = answer == "Complete"
        all {
          scans' = scans.union(Set({ at: now, n: spent })),
          page' =
            if (answer == "Gone") { ...asked, state: "NotFound" }
            else if (answer == "DetailsFailed") { ...asked, state: "Unreachable" }
            else if (answer == "HarvestFailed") { ...asked, state: "Found", inferredState: "Unavailable" }
            else { ...asked, state: "Found", inferredState: "Scanned", inferred: signals },
          cache' = if (complete) { present: true, at: now, inferred: signals, truth: signals } else cache,
        }
      },
    }
  }

  action step = any { tick, worldChanges, openPage }

  // --- Safety ---------------------------------------------------------------

  // INV-1 (I-BRA-1/5): shown inferences are exactly what public signals gave.
  val inferencesArePublicOnly = and {
    page.inferred.subseteq(page.truth),
    page.inferredState == "Scanned" implies page.inferred == page.truth,
  }
  // INV-2: public pages spend a bounded share of the shared token.
  val publicShareIsBounded =
    spentInHour(now) * MAX_REQUESTS_PER_SCAN <= SCANS_PER_HOUR * MAX_REQUESTS_PER_SCAN
  // INV-3: a page never asks GitHub below the floor before the reset.
  val floorProtectsScans =
    page.asked implies (page.budgetBefore.remaining >= FLOOR
                        or page.renderedAt >= page.budgetBefore.resetAt)
  // INV-4: a busy page always has a cause that time removes.
  val busyHasACauseThatPasses =
    page.state == "Busy" implies (page.spentBefore >= SCANS_PER_HOUR
      or (page.budgetBefore.remaining < FLOOR and page.renderedAt < page.budgetBefore.resetAt))
  // INV-5: nothing older than the TTL is shown.
  val shownScanIsFresh =
    page.state == "Found" implies page.renderedAt - page.scannedAt < TTL
  // INV-6: a failure is named, never shown as "not found" or "none inferred".
  val failuresAreNamed = and {
    page.state == "NotFound" implies page.answer == "Gone",
    (page.inferredState == "Scanned" and page.asked) implies page.answer == "Complete",
    page.answer == "HarvestFailed" implies page.inferredState == "Unavailable",
  }
  // INV-7: a claim its author withdrew is not shown.
  val withdrawnClaimsAreHidden = page.claims == page.liveClaims

  val allSafe = and {
    inferencesArePublicOnly, publicShareIsBounded, floorProtectsScans,
    busyHasACauseThatPasses, shownScanIsFresh, failuresAreNamed, withdrawnClaimsAreHidden,
  }

  // --- Reachability witnesses (each must be REFUTED) --------------------------

  val fullPageIsImpossible =
    not(page.state == "Found" and page.inferred.size() > 0 and page.claims.size() > 0)
  val cachedPageWhileAllowanceSpentIsImpossible =
    not(page.state == "Found" and not(page.asked) and page.spentBefore >= SCANS_PER_HOUR)
  val scanAfterResetIsImpossible =
    not(page.asked and page.budgetBefore.remaining < FLOOR and page.answer == "Complete")
}
