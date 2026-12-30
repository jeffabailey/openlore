// Evidence-based philosophy inference (ADR-015): one repo, its scans and one owner's queue.
module philosophy_inference {
  type Read = str   // "Complete" | "Partial" (tree cut short, or file contents not read) | "Failed"
  type Item = { p: str, origin: str, state: str } // origin "Rule" | "Model"; state "Pending" | "Published" | "Declined"

  pure val PATHS = Set("dependency-pinning")       // a file path proves it
  pure val CONTENT = Set("continuous-integration") // only file contents prove it
  pure val JUDGED = Set("hexagonal-architecture")  // no rule; a model may suggest it
  pure val ALL = PATHS.union(CONTENT).union(JUDGED)

  var truth: Set[str]          // ghost: what the repo's files show now
  var quoted: Set[str]         // ghost: philosophies the repo's text has a sentence for
  var page: Set[str]           // the public page's inferences
  var pageTruth: Set[str]      // ghost: truth when the page was scanned
  var queue: Set[Item]
  var lastRead: Read
  var before: Set[Item]        // ghost: queue before the last step
  var lastStep: str

  pure def fires(t: Set[str], read: Read): Set[str] =
    if (read == "Complete") t.intersect(PATHS.union(CONTENT))
    else if (read == "Partial") t.intersect(PATHS)
    else Set()

  pure def held(q: Set[Item]): Set[str] = q.map(i => i.p)

  action init = all {
    truth' = Set(), quoted' = Set(), page' = Set(), pageTruth' = Set(), queue' = Set(),
    lastRead' = "Failed", before' = Set(), lastStep' = "Init",
  }

  action repoChanges = {
    nondet t = PATHS.union(CONTENT).powerset().oneOf()
    nondet q = JUDGED.powerset().oneOf()
    all { truth' = t, quoted' = q, page' = page, pageTruth' = pageTruth, queue' = queue,
          lastRead' = lastRead, before' = queue, lastStep' = "RepoChanges" }
  }

  action publicScan = {
    nondet read = Set("Complete", "Partial", "Failed").oneOf()
    all { page' = fires(truth, read), pageTruth' = truth, truth' = truth, quoted' = quoted, queue' = queue,
          lastRead' = read, before' = queue, lastStep' = "PublicScan" }
  }

  action ownerScan = {
    nondet read = Set("Complete", "Partial", "Failed").oneOf()
    val found = fires(truth, read)
    val kept = if (read == "Complete")
        queue.filter(i => not(i.state == "Pending" and i.origin == "Rule" and not(i.p.in(found))))
      else queue
    val new = found.exclude(held(queue)).map(p => { p: p, origin: "Rule", state: "Pending" })
    all { queue' = kept.union(new), truth' = truth, quoted' = quoted, page' = page, pageTruth' = pageTruth,
          lastRead' = read, before' = queue, lastStep' = "OwnerScan" }
  }

  // The model may answer anything; code keeps an answer only if its quote is in the text.
  action modelSuggests = {
    nondet answer = ALL.powerset().oneOf()
    val checked = answer.intersect(JUDGED).intersect(quoted).exclude(held(queue))
    all { queue' = queue.union(checked.map(p => { p: p, origin: "Model", state: "Pending" })),
          truth' = truth, quoted' = quoted, page' = page, pageTruth' = pageTruth,
          lastRead' = lastRead, before' = queue, lastStep' = "ModelSuggests" }
  }

  action ownerDecides = all {
    queue.exists(i => i.state == "Pending"),
    nondet i = queue.filter(i => i.state == "Pending").oneOf()
    nondet s = Set("Published", "Declined").oneOf()
    all { queue' = queue.exclude(Set(i)).union(Set(i.with("state", s))),
          truth' = truth, quoted' = quoted, page' = page, pageTruth' = pageTruth,
          lastRead' = lastRead, before' = queue, lastStep' = "OwnerDecides" }
  }

  action step = any { repoChanges, publicScan, ownerScan, modelSuggests, ownerDecides }

  val pageIsProved = page.subseteq(pageTruth)
  val pageHasNoModelOutput = page.intersect(JUDGED) == Set()
  val onlyTheOwnerPublishes = queue.filter(i => i.state == "Published" and not(i.in(before))) == Set()
    or lastStep == "OwnerDecides"
  val decisionsSurviveScans = lastStep != "OwnerDecides" implies
    before.filter(i => i.state != "Pending").subseteq(queue)
  val partialReadWithdrawsNothing = (lastStep == "OwnerScan" and lastRead != "Complete") implies before.subseteq(queue)
  val completeScanLeavesNoStaleRule = (lastStep == "OwnerScan" and lastRead == "Complete") implies
    queue.filter(i => i.state == "Pending" and i.origin == "Rule").map(i => i.p).subseteq(truth)
  val modelNeedsAQuote = lastStep == "ModelSuggests" implies queue.exclude(before).map(i => i.p).subseteq(quoted)
  val allSafe = all { pageIsProved, pageHasNoModelOutput, onlyTheOwnerPublishes, decisionsSurviveScans,
    partialReadWithdrawsNothing, completeScanLeavesNoStaleRule, modelNeedsAQuote }

  val contentInferenceIsImpossible = page.intersect(CONTENT) == Set()
  val withdrawalIsImpossible = not(lastStep == "OwnerScan" and before.exists(i => not(i.in(queue))))
  val modelSuggestionPublishedIsImpossible = not(queue.exists(i => i.origin == "Model" and i.state == "Published"))
}
