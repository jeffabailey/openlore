# Architecture brief: github\-proof\-social\-accounts

## Paradigm

functional

## Shared records

None.

## Slices

### S1

#### Targets

crates\/claim\-domain\/src\/identity\_link\.rs

Extend

```text
The link reference carrier and its admission rules, the two-source decision, the proof source, the three verdict tokens and the narrowed check_on_profile.
```

crates\/claim\-domain\/src\/authority\.rs

Extend

```text
OwnerProofRead and ProofNoLongerHolds, and the owner tier reading both sources.
```

crates\/ports\/src\/github\.rs

Extend

```text
The SocialAccount port value.
```

crates\/ports\/src\/lib\.rs

Extend

```text
GithubPort::read_social_accounts.
```

crates\/ports\/src\/identity\_link\_check\.rs

Extend

```text
LinkCheck carries the optional proof source.
```

crates\/adapter\-github\/src\/lib\.rs

Extend

```text
One request method for the social-accounts endpoint through the existing reshape and redirect path.
```

crates\/adapter\-atproto\-did\/src\/identity\_lookup\.rs

Extend

```text
The guarded_for_cli constructor.
```

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs

Extend

```text
The v10 proof_source column on insert and decode; the new schema_v10.rs sits beside schema_v9.rs and is wired from lib.rs.
```

crates\/cli\/src\/wiring\.rs

Extend

```text
Wire IdentityLookupPort into the CLI root through IdentityLookup::guarded_for_cli, reading OPENLORE_ATPROTO_DIRECTORY_BASE for the resolver and directory base and OPENLORE_ALLOW_LOOPBACK_HTTP for debug-build loopback admission (a release build refuses it), defaulting to the production endpoints under TransportPolicy::HttpsPublicOnly; and keep handing each verb the narrowest set, so identity list and the offline readers gain nothing.
```

crates\/cli\/src\/verbs\/identity\_link\.rs

Extend

```text
Read the second source when the bio does not prove, resolve handles, record the source.
```

crates\/cli\/src\/verbs\/identity\_verify\.rs

Extend

```text
Thread the social read and the resolver through recheck_and_record, which authority verify and the sign-time refresh share.
```

crates\/cli\/src\/verbs\/identity\_reads\.rs

Extend

```text
Carry the social-accounts answer beside the profile observation.
```

crates\/cli\/src\/render\/identity\.rs

Extend

```text
Plain wording for the new verdicts and the remediation naming the social-accounts field and the four-link limit; and the E14 surface: every shown line names the DID, the account by login AND numeric GitHub id, and which source proved it ("the bio names the DID" or "the Bluesky link in the social accounts proved it"). The numeric id is new here: the line shows only the login today.
```

crates\/openlore\-review\-app\/src\/routes\/github\_link\.rs

Extend

```text
The link route reads both sources in the request.
```

crates\/openlore\-review\-app\/src\/routes\/review\.rs

Extend

```text
permit_for adds the owner social-accounts read to its per-request memo.
```

crates\/openlore\-review\-app\/src\/scan\.rs

Extend

```text
The scan re-verification gate consumes the two-source proof.
```

crates\/review\-domain\/src\/link\_plan\.rs

Extend

```text
The link plan and its refusal carry the new verdicts and the source.
```

crates\/review\-domain\/src\/kpi\.rs

Extend

```text
The refusal mapping follows the rename; the label becomes proof_failed.
```

xtask\/src\/check\_arch\.rs

Extend

```text
The new confinement rule, the extended readers rule and the extended evidence allowlist.
```

crates\/adapter\-duckdb\/src\/probe\.rs

Extend

```text
Add the v10 head to supported_version.
```

crates\/adapter\-duckdb\/src\/lib\.rs

Extend

```text
Declare mod schema_v10, append its run_migration after v9, and create the new schema_v10.rs beside schema_v9.rs with its own version constant.
```

crates\/openlore\-review\-app\/src\/routes\/share\.rs

Extend

```text
Rename site for OwnerProofRead and ProofNoLongerHolds.
```

crates\/review\-domain\/src\/share\.rs

Extend

```text
Rename site for OwnerProofRead and ProofNoLongerHolds.
```

crates\/review\-domain\/src\/plans\.rs

Extend

```text
Rename site for OwnerProofRead and ProofNoLongerHolds.
```

crates\/cli\/Cargo\.toml

Extend

```text
Register the new acceptance oracle as a [[test]] entry so its cargo test --test target exists.
```

crates\/viewer\-domain\/src\/linked\_identity\.rs

Extend

```text
The second public verification surface E14 is judged on: render_standing gains the numeric GitHub id beside the login and the source phrase on the verified line, from the same local check, read-only and with no GitHub or resolver request (ADR-085 section 6, unchanged).
```

crates\/review\-domain\/src\/views\/publish\.rs

Extend

```text
MISSED rename and wording site: bio_no_longer_holds_page still tells the user "Your DID is no longer in the bio ... Put your DID back", though the refusal now means neither source proved it. Rename it to proof_no_longer_holds_page and correct the text.
```

crates\/review\-domain\/src\/views\/repos\.rs

Extend

```text
MISSED wording site, the second one under the two-source refusal rule: needs_reverifying_message says "Your DID is no longer in the bio ... Put it back", though its own doc comment already says "whose proof no longer holds". Its pin passes on the old sentence, so the surface is green and wrong.
```

crates\/openlore\-review\-app\/src\/proof\_sources\.rs

Create

```text
The request shell the publish-gate repair needs: it owns the two-source read loop in one place - the owner profile, the social accounts when the bio does not prove, and the resolutions for exactly the handles handles_to_resolve planned - and hands the collected answers to the pure gate. Declared now because the gate repair gave the review app a resolving shell that the earlier closure did not name.
```

crates\/review\-domain\/src\/views\/queue\.rs

Extend

```text
Three live bio-only proof-gone sentences, each reached exactly when the two-source check failed: account_check_message Failed arm, skipped_repo_message AccountUnverified arm, and the GithubStep::NeedsReverify alert. The outage arm of account_check_message must NOT change.
```

crates\/review\-domain\/src\/views\/github\.rs

Extend

```text
Two sites: the LinkNotPublished::ProofGone sentence, which is bio-only after a failed two-source check, and the "Prove your GitHub account is yours" INSTRUCTIONS paragraph, which still tells every new user to add a DID to their bio - the exact thing promise P1 removes.
```

crates\/openlore\-review\-app\/src\/routes\/github\.rs

Extend

```text
The onboarding Verify route: check_bio (:290) and listings_for_moves (:260) move from the bio-only prove_ownership to the shared prove_ownership_from_sources, fed by proof_sources::read_in_request; unverify_if_listed (:417) keeps its predicate, which the shared decider makes safe for outages.
```

tests\/acceptance\/github\_proof\_social\_accounts\.rs

#### Verification

```text
cargo test --test github_proof_social_accounts
cargo test -p claim-domain identity_link
cargo test -p adapter-github --test social_accounts_shape
cargo test -p adapter-duckdb --test identity_link_checks_probe
cargo test --test review_app_publish_permit_alone
cargo test --test identity_link --test identity_link_core --test identity_link_readers
cargo xtask check-arch
cargo test -p review-domain
cargo test --test review_app_core --test review_app_repos_and_accounts_core
cargo test -p viewer-domain
cargo test -p openlore-review-app
cargo test --test review_app_identity_link_readers --test viewer_linked_identity
```

#### Supports

tests\/acceptance\/support\/mod\.rs

tests\/acceptance\/support\/identity\_links\.rs

crates\/test\-support\/src\/fake\_github\_accounts\.rs

crates\/test\-support\/src\/fake\_atproto\.rs

crates\/test\-support\/fixtures\/github\/users\_social\_accounts\.json

#### Public oracle

```text
Through the real openlore binary against the loopback GitHub and atproto fakes: the profile of jeffbailey has NO DID anywhere in its bio and one social account https://bsky.app/profile/jeff.openlore.dev whose handle the resolver maps to did:plc:test-jeff with a DID document that names the handle back. Run: openlore identity link github jeffbailey --yes, then openlore identity list, then openlore identity verify --github jeffbailey.
```

```text
The link publishes as did:plc:test-jeff sameAs github:jeffbailey with the profile URL and the account-number URI as evidence; identity list shows github:jeffbailey verified today and names the social-accounts source; identity verify records exactly one further check, verified from social_accounts; and the recorded GitHub request paths for that verify are exactly /users/jeffbailey and /users/jeffbailey/social_accounts, with exactly one resolveHandle call. Separately, a profile whose bio DOES name the DID verifies with /users/jeffbailey as its only GitHub request and no resolveHandle call at all.
```

```text
With the same empty bio and the social account changed to https://bsky.app/profile/someoneelse.bsky.social, which resolves to another DID, the same commands publish nothing and record link_different_did; with the social account removed they record link_absent and the message names the social-accounts field; with the resolver answering 503 they record NOTHING and say so, leaving identity list unchanged. A design that read the social-accounts endpoint even when the bio proved the DID fails the request-path assertion.
```

##### Promises

P1

P2

P3

P4

#### Prefactoring

```text
L1 rename, behaviour preserving: claim_domain::authority::OwnerBioRead becomes OwnerProofRead and SigningRefusal::BioNoLongerHolds becomes ProofNoLongerHolds across the measured footprint of 10 files, 38 lines and 39 occurrences (claim-domain authority.rs, review-app routes review.rs and share.rs, review-domain kpi.rs, share.rs and plans.rs, review-domain tests domain_contracts.rs and page_contracts.rs, and the acceptance files review_app_core.rs and review_app_repos_and_accounts_core.rs), with the KPI label still bio_failed and the bio still the only source read. This makes the follow-up change easier: the social-accounts source is then added to the gate in a diff that contains only the behaviour change, with no rename noise over the publish path that BR-RRA-1 protects.
```

```text
Every permit and every refusal the gate decides today, including NotOwnedByListedAccount, OrgOwned, RepoGone, RepoRenamed and Unfinished, and the audit event emitted on a passing publish check.
```

tests\/acceptance\/review\_app\_publish\_permit\_alone\.rs

##### Verification

```text
cargo test --test review_app_publish_permit_alone
cargo test -p review-domain
cargo test --test review_app_core
cargo test --test review_app_repos_and_accounts_core
```

#### Records

##### Decisions

```text
Proof source order: the bio is checked first because it arrives free in the read_account body the check already makes; the profile social accounts are read only when the bio does not name the signer DID. The verdict is a disjunction of the two sources: a DID named by either one verifies. The order changes cost, never which DID verifies.
```

```text
Two sources naming different DIDs is not a conflict and never a refusal: both fields are owner-only editable, so both are owner assertions, exactly as ADR-076 section 4 already admits several DIDs in one bio. An account with two DIDs each verified by its own reader reads Contested under the unchanged ADR-085 section 5 rule. No conflict state and no precedence between the sources.
```

```text
Carrier for a Bluesky profile link: the sum BlueskyProfileRef = Did(String) | Handle(String), private fields, built only by the total smart constructor bluesky_profile_ref(&str) -> Option<BlueskyProfileRef>; owning module crates/claim-domain/src/identity_link.rs. The pure core owns every proof-admission rule; no adapter, route or verb parses a bsky.app URL.
```

```text
GitHub provider slug is not load-bearing: an entry is decided by the property of its URL (a bsky.app profile URL), never by the designation bluesky. A link a user stored as generic therefore counts, and no provider allowlist exists.
```

```text
Carrier for the social-accounts observation: SocialAccount { provider: String, url: String } is CREATED in claim_domain::identity_link, because claim_domain::authority::OwnerProofRead names it and claim-domain may not depend on ports, and it is RE-EXPORTED from crates/ports/src/github.rs beside the RepoFacts and RepoOwnerKind precedent so the port trait can name it. It is read by the new GithubPort::read_social_accounts(login) as exactly one GET /users/{login}/social_accounts on the existing public /users/... allowlist, through the same strict reshape and the same at-most-one-same-host-redirect policy as read_account (ADR-087 section 4).
```

```text
Carrier for which source proved a link: ProofSource = Bio | SocialAccounts, carried by ProvenLink and by the recorded check. CheckVerdict::Verified stays ONE token, so every existing verdict-equals-Verified authority site (claim_domain::authority person tier, link_view association and contest rules) keeps its meaning with no change.
```

```text
The verdict algebra extension is additive: three new tokens link_absent, link_different_did and handle_unresolved. did_missing, no_bio and different_did stay decodable for the insert-only history but a person link check no longer produces them, because the actionable remediation is now the social-accounts link, not the bio. account_not_found and Verified are unchanged.
```

```text
The recorded proof source is a nullable proof_source column on identity_link_checks, in migration v10 with its own crates/adapter-duckdb/src/schema_v10.rs and version constant, registered in the lib.rs migration chain and in probe.rs supported_version. The column is additive in MEANING but not in mechanism: v10 REWRITES the table rather than altering it, because the v7 DDL pins the verdict vocabulary in a CHECK (verdict IN (...)) constraint, this design adds three verdicts to it, and DuckDB can neither drop nor alter a CHECK. Every row is carried over with its own check_id, so the insert-only history is unchanged - same rows, same ids, same order, one NULL source column added - and latest_checks, which breaks ties on check_id, still decides exactly as before. v9 is NOT free: schema_v9.rs is imported_candidates with IMPORTED_CANDIDATES_VERSION = 9, so v10 is the next free head. The ADR-085 section 7 identity_link_checks table itself stays at v7; v10 only widens and extends it. A pre-v10 row reads None and renders without a source phrase. How an older binary fails, in order: first probe_schema_version reads the store version at open and refuses any store newer than its own supported_version with StorageSchemaMismatch, before any identity read runs, so an older binary against a v10 store fails AT OPEN, not in the identity read; second, and only within one schema version (token drift from a sibling build at the same version), decode_check keeps its loud refusal naming the unknown token, so a verdict is never misread. No downgrade path is designed.
```

```text
Handle-to-DID resolution reuses IdentityLookupPort::resolve_identity. Its answer is confirmed by more than the handle: confirmed_identity returns an identity only when the resolver maps the handle to a DID AND that DID document names the DID itself in id AND lists at://<handle> in alsoKnownAs AND declares an #atproto_pds AtprotoPersonalDataServer service. Any of those missing is IdentityLookupError::NotFound, so a one-way alias someone else set cannot grant a proof, and a DID with no usable document cannot either. Consequence for the verdict: handle_unresolved covers every one of those cases, not only "no such handle", so the user-facing text says the handle did not resolve to a usable Bluesky account rather than that the handle does not exist. No new port. The CLI root gains the capability through a new IdentityLookup::guarded_for_cli constructor over the same SSRF-guarded client; the review app reuses its wired app.identity; the indexer gains nothing.
```

```text
Resolution budget: DID-form links are compared byte-wise first at zero cost; only then are handle-form links resolved, in profile order, at most BLUESKY_LINK_LIMIT = 4 of them, duplicates by normalized reference counted once, stopping at the first match. The cap stops a crafted profile carrying many bsky.app links from amplifying one check into many resolver requests for every federated reader that re-checks it.
```

```text
Fail closed: a GitHub failure or shape error on either read, and IdentityLookupError::Unavailable from the resolver, record no check and mint no permit; stored state is unchanged. IdentityLookupError::NotFound is a DECISION, not an outage: it records handle_unresolved. Carrier: RecheckUnreadable<E> gains ResolutionUnavailable(String).
```

```text
The review-app owner-tier gate (ADR-089 section 2) reads both sources in the same request: OwnerBioRead becomes OwnerProofRead { bio, social_accounts } and SigningRefusal::BioNoLongerHolds becomes ProofNoLongerHolds(u64); the KPI label bio_failed becomes proof_failed. The social-accounts read uses the login from the same read_person_by_id body and happens only when that bio does not hold the signer DID; the per-request memo of ADR-089 section 4 shares it across a batch.
```

```text
Request budget arithmetic, amending ADR-076 section 2, ADR-087 section 6 and the ADR-089 consequences: one person proof check costs 1 GitHub request when the bio proves it and 2 when it does not (3 with the ADR-085 id fallback). Handle resolution is an atproto request, not GitHub budget. Anonymous 60 per hour: authority verify per person subject 1-3 (was 1-2); a review-app preview or confirm up to 3 (was 2); a scrape with authority is unchanged.
```

```text
Cross-layer algebra. Domain (claim-domain::identity_link): states are the admitted link references and the closed verdict set; operations are parse, compare, decide and name-the-refusal; observations are the verdict and the proof source. Application (CLI verb, review-app route): states are the phases account-read, social-read, resolving and decided; the only outcomes are a recorded verdict, a refusal, and unreadable-records-nothing. Adapter (adapter-github, adapter-atproto-did): protocol, decoding, redirect and rate-limit failures all map to the unreadable outcome. Infrastructure (adapter-duckdb): the insert-only check row with its nullable proof source; a replayed check appends and never updates.
```

```text
Functional paradigm (ADR-007, ADR-009 hexagonal): the URL admission rules, the DID comparison, the two-source decision and the refusal precedence are pure total functions in claim-domain::identity_link, which holds their data; the two GitHub reads and the resolution are the effect shell in the CLI verb and the review-app route, which pass answers in as data through a resolver closure, exactly as recheck_link already threads its second read. No new crate, no class, and no proof rule in effectful code.
```

```text
check_on_profile (the scrape github user path, ADR-085 UC-8) narrows rather than grows: a profile already in hand can still PROVE a link through its bio but can no longer DISPROVE one, because the second source was not read. It returns a check only for Verified; otherwise nothing is recorded and the standing is unchanged, so scrape gains no request.
```

```text
Claim-to-checker mapping. Quint 0.33.1 with the Apalache backend covers the protocol claims, because they are about state, ordering, a failure window at every read and a bounded request budget: the five invariants of docs/architecture/models/github_social_accounts_proof.qnt, each verified at a 12-step bound and each refuted by its own mutant, plus three traces witnessing the product promises. Quint cannot cover the remaining claim, that a URL which is not exactly a bsky.app profile URL can never become a BlueskyProfileRef and that the normalization is canonical and total in its stated order (measure the candidate as given for the cap and ASCII, strip at the first # then the first ?, admit the rest), because a Quint str is an atom with no character indexing or concatenation, so a character-level parser is not expressible. That claim needs Agda over the parser type, or a bounded character-sequence model in TLA+ with TLC; neither tool is installed on this host, so the claim is INDETERMINATE and its DESIGN safety axis is BLOCKED, resting meanwhile on the three executable property laws. It was an install-or-waive decision for the human, never a silent downgrade. The model is protocol-level and has no admission atoms, so neither the E3 stripping amendment nor this ordering repair changes anything in it and it was not re-run.
```

```text
Oracle scope of this slice: the recorded public-oracle chain drives the CLI path end to end through the real openlore binary, because that is the slice thin vertical path. The review-app gate consumes the SAME shared contract at a second composition root; its observation is pinned by the ADR-089 property over every request path (the Refinement law here), by the existing tests/acceptance/review_app_publish_permit_alone.rs the prefactoring move preserves, and by the architectural and contract checks. This is one capability observed at two driving ports, not two values: the product slice is not re-sliced and no second oracle is invented.
```

```text
Recorded human waiver, Jeff Bailey, 2026-11-30. Affected claim, as amended the same day by the E3 product-owner decision and ordered by the R14 repair: a URL that is not exactly a bsky.app profile URL can never become a BlueskyProfileRef, and the normalization is canonical and total in its stated order - measure the candidate as given for the 2048-byte cap and ASCII, then strip at the first # and then at the first ? of what remains, then admit the rest rigidly. The human waived installing Agda or the TLA+ tools for this Request, so no formal proof of that claim will be produced here. Reason given: the admission rules are rigid, and the claim is covered by the three executable property laws at DELIVER (the ordered canonical round trip including a fragment that contains a question mark, exact admission including the pre-strip size and ASCII refusals, bsky.app.evil.example and a percent-encoded traversal segment, and no prefix or letter-case match of a DID). Consequence, which neither the waiver, the E3 amendment nor this ordering repair changes: the proof stays INDETERMINATE and the claim DESIGN safety axis stays Blocked in its closure row. The property laws do not replace the proof and must never be read as one. The five protocol invariants verified with Quint and Apalache are unaffected. Re-open the proof if a URL-admission defect reaches a user or if the admission rules stop being rigid.
```

```text
CLI configuration of the atproto side, adopting the two names the authored oracle pins. OPENLORE_ATPROTO_DIRECTORY_BASE is ONE base serving both com.atproto.identity.resolveHandle and the DID documents, so a single test double answers both; unset means the production resolver and PLC directory. OPENLORE_ALLOW_LOOPBACK_HTTP is a development-build seam: in a debug build the value 1 selects TransportPolicy::HttpsOrLoopbackHttp, and a RELEASE build REFUSES the variable loudly rather than ignoring it, exactly as OPENLORE_INDEXER_ALLOW_LOOPBACK_HTTP already does. Both are read in the CLI composition root at the point where IdentityLookup::guarded_for_cli is built, and nowhere else. Both names are adopted rather than invented: they follow the conventions already in this repository, OPENLORE_GITHUB_API_BASE for a driven-adapter base and the INDEXER/REVIEW_APP ALLOW_LOOPBACK_HTTP pair for loopback admission. The production default is unchanged: HTTPS-only, loopback admission off, every lookup SSRF-guarded through GuardedResolver (U-49), and there is no unguarded constructor to reach.
```

```text
The proof source stays OFF the wire; the public verification surfaces name it instead. Decided 2026-12-01 by the human (Jeff Bailey), resolving examiner expectation E14. ADR-084 claim contract is unchanged and no proof_source field is published. Rationale: a signer-asserted source field on the wire is a statement a reader must not trust, and readers re-check both public sources themselves, which is exactly what promise P4 guarantees. What this design states instead as an observable fact: the public verification surfaces name the account (its login AND its numeric GitHub id), the DID, and which source proved it - the CLI identity verify and identity list output and the viewer rendering of the link both say either "the bio names the DID" or "the Bluesky link in the social accounts proved it". E14 is judged on those surfaces. Consequence for the targets: both renderers gain the numeric id and the source phrase, since neither shows the id today.
```

```text
Who authors the three parser property laws. L2 (ordered canonical round trip with stripping), L3 (exact admission, including the pre-strip size and ASCII refusals) and L4 (no prefix, extension or letter-case match of a DID) are authored by CRAFT, in the pure core at the locator each law already declares, claim_domain::identity_link::bluesky_profile_ref, with the generator domain, size bound, seed policy, must-include cases, shrinking, independent observation and falsifier those rows state. They are not the acceptance oracle: the authored oracle pins only their user-visible consequences, by example, and says so. This records the authoring owner explicitly; it changes no law, no generator and no obligation.
```

```text
How the proof source REACHES the E14 renderers, end to end. The source is written on the v10 row, then: LATEST_CHECKS_SQL selects proof_source alongside verdict in both its inner and outer projection and decode_check reads it as Option<ProofSource>; LinkCheck carries it across IdentityLinkCheckReadPort::latest_checks; LatestCheck gains proof_source: Option<ProofSource>; and link_view carries it into LinkStanding::Associated { checked_at, proof_source }, from where the CLI renderer and the viewer renderer print the phrase. Carrier justification: only Associated names a passing check, so only Associated carries the source. ProofGone deliberately does NOT: its verdict token already names what was looked at and found missing, so a source there would be a second way to say the same thing. NotChecked and Contested carry none by construction. Adding a field to Associated also changes every exhaustive match on it - suggests_recheck in claim-domain and the two renderers - which is the intended compile-time push: a renderer cannot forget the source. The source is display-only and carries no authority: see the law below.
```

```text
Disposition of the two retired-promise reader scenarios, decided per scenario on what each one actually guards, for the acceptance designer to execute. BOTH ARE REWRITTEN, not deleted, because each guards something the approved replacement scenario reading_my_github_profile_alone_never_takes_my_verified_standing_away does not. (1) reading_a_person_shows_their_link_has_lost_its_proof_at_no_extra_github_cost (line 855) guards a REQUEST COUNT, not a standing: it captures the asked-before count and asserts the target record is read exactly once. That guard is worth more under the two-source design than before, because the whole point of the narrowing is that a person-page read gains NO social-accounts request and NO resolution. Rewrite it to keep the zero-cost observation and assert the narrowed behaviour at it: after the bio drops the DID, the person read still asks for the target record exactly once and asks for nothing else, records NO check, and the standing stays verified in both the read output and identity list. Its name stays accurate. (2) reading_a_renamed_account_refreshes_its_link_once (line 943) guards the RENAME REFRESH path: that reading a renamed account refreshes its link once, under the login GitHub serves now. That path is still live in the PROVING direction, which no other scenario covers. Rewrite it by flipping its premise: keep the rename and the once-only read, but let the profile still PROVE the DID instead of dropping it, and assert that one read records the refreshed verified check under the new login_seen; its records-nothing arm, when the profile does not prove, is then the same fact scenario (1) pins and need not be repeated. If the acceptance designer finds on authoring that the proving direction of the rename is already pinned elsewhere, deleting (2) as superseded is acceptable; (1) is not deletable, because its request-count guard exists nowhere else.
```

```text
Two pure helpers keep the budget laws reachable from an ASYNC root without restating any proof rule in a shell. bio_proves(observation, signer) answers only whether the cheap source already proves, and handles_to_resolve(observation, accounts, signer) returns the handles one check must resolve, in profile order and at most BLUESKY_LINK_LIMIT of them, EMPTY when the bio or a DID-form link already proves. handles_to_resolve is a PLAN OF WORK, never a verdict: check_link_with_social alone decides, and a property asserts the decider never asks for a handle outside the plan, which is what stops the plan and the decision from drifting into two rules. They exist because the review-app roots are async and cannot resolve lazily inside the pure decider closure, so without a plan they would either restate the precedence in the shell (the defect this design forbids) or spend resolutions the L5/L6 budget laws forbid.
```

```text
Review-app refusal mapping, CORRECTED. My earlier statement - that the new refusals show when a Bluesky link was found and the existing bio refusal when none was - was never what the code does, and its premise was outright FALSE for the onboarding Verify route, which never looked for a link at all. The truth: OwnershipRefusal keeps its variants (DidMissing, DifferentDid, NoBio, IdentityChanged, AccountNotFound, GithubUnavailable), and prove_ownership_from_sources returns the DECIDED BIO refusal even when a Bluesky link was found and failed, because that crate adds no social variants. So the variant CANNOT tell the user which source failed. Two consequences, both load-bearing. First, once the Verify route moves to the shared decider, every proof path does look for the link, so the premise "these sentences are reached only after a check that looked for a Bluesky link" becomes TRUE - stated here as it will be, not as it was. Second, because the variant cannot distinguish the source, every sentence those variants render MUST name both sources; a frozen bio-only sentence is then not merely incomplete but wrong for a user whose link was found and failed.
```

```text
The review-app publish gate reaches the SAME two-source proof as every other path, handle-form links included. The gap this repairs was real and the shipped code admitted it: social_accounts_name matches DID-form links only, and its own comment calls that "the only one a caller with no handle resolver - the review-app owner-tier gate - can make". The consequence was a user-visible regression for exactly the users P1 targets: a person whose only proof is a handle-form Bluesky link verifies at scan, where the scan path does resolve, and is then refused at publish with ProofNoLongerHolds, which marks the account unverified and hides their suggestions until a later scan re-verifies. That is the CLI/review-app divergence the gate reuse row forbids. The repair keeps the gate pure and the plan-not-verdict discipline intact: OwnerProofRead::Proof gains the RESOLUTION RESULTS the request shell already obtained, computed from handles_to_resolve plan before the pure decision is made, exactly as the CLI effect shell does. The shell resolves; may_sign still decides alone. The read stays same-request and uncached (ADR-085 C-GDL-10, ADR-089 section 2 unchanged).
```

```text
The gate decision over the resolutions, with outage and decision kept apart. may_sign permits when the bio proves, else when a DID-form link names the signer byte-equal, else when a PLANNED handle resolved to the signer. For every handle handles_to_resolve planned: Did(d) with d equal to the signer permits; Did(other) and NoAccount are DECISIONS that this link does not prove; Unavailable, AND a planned handle for which the shell supplied no answer at all, are an OUTAGE. An outage yields SigningRefusal::Unfinished - no permit, nothing recorded, the account NOT marked unverified, the card unchanged - never ProofNoLongerHolds. ProofNoLongerHolds is reached only when every planned handle gave a decision and none proved. Treating a missing answer as an outage rather than a refusal is deliberate: it makes an incomplete shell fail closed instead of silently disproving a real link, and it makes the plan-not-verdict discipline enforceable, because a shell that skips a planned handle gets Unfinished rather than a false refusal.
```

```text
Publish-time resolution budget. The request shell computes its plan with handles_to_resolve, so the publish path inherits the same bounds as every other path: at most BLUESKY_LINK_LIMIT = 4 resolutions, deduped by normalized reference, and ZERO when the bio or a DID-form link already proves - which is the common case, so the common publish costs no resolution at all. The ADR-089 section 4 per-request memo extends to the resolutions, so a batch of up to 25 suggestions over one account resolves that account once. Request arithmetic amended: a preview or confirm costs up to 3 GitHub requests as already recorded, plus at most 4 atproto resolutions, which are not GitHub budget.
```

```text
Precise inventory of the user-facing proof wording, so a later reader can tell what remains from what is done. Row 31 still-passes-if said "the account card that asks for a re-verify" remained bio-only; that card is views/repos.rs::needs_reverifying_message, which WAS declared and migrated, so that phrasing is now stale. The complete set under the two-source wording rule is five refusal surfaces: views/publish.rs::proof_no_longer_holds_page (done), views/repos.rs::needs_reverifying_message (done), views/queue.rs::account_check_message Failed arm, views/queue.rs::skipped_repo_message AccountUnverified arm, views/queue.rs GithubStep::NeedsReverify, and views/github.rs::link_not_published_reason ProofGone arm - the last four declared in this round. Beside them, one INSTRUCTIONS surface, views/github.rs::github_page, which the refusal rule does not cover and which is declared separately. Two arms must NOT change and are named so nobody migrates them by pattern: account_check_message NotReached, which is the outage wording, and link_not_published_reason NotProven, which is already source-neutral. On the CLI side the equivalent owners are render/identity.rs check_plainly, source_phrase and remediation_for, already landed.
```

```text
SUPERSEDES my earlier decline of this group, whose premise the candidate review refuted. I had declined to reword the OwnershipRefusal sentences because their pages are pinned by existing acceptance files and because I believed they were reached only when no Bluesky link was found. The second half was false - the onboarding Verify route never looked for a link - and once that route moves to the shared decider the sentences are reached after a check that DID look, while the variant still cannot say which source failed. So the rewording is REQUIRED, not optional, and the pinned-page migration is a cost to accept rather than a reason to decline. Corrected inventory, by variant AND render site: three bio-only variants render at TWO sites - the ownership-verify notice (DidMissing at views/github.rs:87, NoBio at :91, DifferentDid at :95) and the publish-preview refusal (DidMissing at :483, NoBio at :487, DifferentDid at :491) - which is six strings, not the four I recorded; plus the account-list line at :272 ("unverified: put your DID back in its bio, then press Verify again"), making SEVEN user-visible strings. IdentityChanged renders at both sites too but is not in this group: it is about the account changing hands, not about a proof source. Every one of the seven takes the two-source wording rule. The pins those pages carry migrate with them; the acceptance designer owns that migration, and it is now required work rather than a declined option.
```

```text
The onboarding Verify route (POST /github) decides through the SAME two-source decider as every other path. It was the fourth proof path and I never declared it: verify, through check_bio at crates/openlore-review-app/src/routes/github.rs:290 and listings_for_moves at :260, calls the bio-only review_domain::ownership::prove_ownership. Two consequences, both demonstrated: a new user who follows that very page new instructions - add the Bluesky link, press Verify - is refused on the same page with a bio-only message; and because check_bio refusal runs unverify_if_listed (:417), pressing Verify UN-VERIFIES an account the scan and the publish gate already proved from its link, which is the flapping defect at a fourth path with a trigger the page itself invites. The repair needs no new type: prove_ownership_from_sources already exists at crates/review-domain/src/ownership.rs:157 and is the shared two-source decider. Both call sites move to it, fed by crates/openlore-review-app/src/proof_sources.rs::read_in_request - the owner profile, then the social accounts when the bio does not prove, then the resolutions for exactly the handles handles_to_resolve planned.
```

```text
Why routing Verify through the shared decider also fixes the un-verify, by construction rather than by a new guard. unverify_if_listed only marks an account unverified when refusal.disproves_ownership() holds, and that predicate covers DidMissing, DifferentDid, NoBio, IdentityChanged and AccountNotFound but NOT GithubUnavailable. prove_ownership_from_sources maps every unreadable outcome - a GitHub failure, a shape error, a resolver outage, a planned handle nobody answered - to GithubUnavailable, and returns the decided bio refusal only when the two-source check actually DECIDED against the signer. So an outage cannot reach the un-verify branch and a decided non-proof still can, which is exactly the outage-versus-decision split the rest of the design states. Budget, unchanged in kind: Verify costs 1 GitHub read when the bio proves and 2 when it does not, plus at most 4 atproto resolutions, deduped, zero whenever the bio or a DID-form link proves, sharing the same per-request memo.
```

##### Constraints

```text
Admitted bsky.app profile URL, in three ORDERED steps; the order is part of the rule. Step 1, measure the candidate exactly as given, before any stripping: at most 2048 bytes AND ASCII only, both over the WHOLE candidate, query and fragment included. Anything longer, or carrying any non-ASCII byte anywhere, is not a Bluesky profile link even if its retained part would have been fine. That is a deliberate choice over checking the retained parts only: the check inspects exactly the bytes received, so no later stripping or decoding step can change what was measured, and it fails closed; its explicit cost is that a link whose query alone exceeds 2048 bytes, or whose query or fragment carries a non-ASCII byte, is refused although the link itself is valid, with "paste the plain profile link" as the remediation. Step 2, strip in this order: cut at the FIRST # and discard it and everything after, then cut what remains at its FIRST ? and discard it and everything after. Fragment first is what makes a fragment containing a ? strip cleanly instead of reading as a query. Step 3, admit what remains rigidly and only this: scheme http or https matched case-insensitively; host exactly bsky.app or www.bsky.app matched case-insensitively; no userinfo and no port; path exactly /profile/<one non-empty segment> with at most one trailing slash; no percent-encoding in the retained parts. Anything else proves nothing. Amended 2026-11-30 by product-owner decision, examiner expectation E3.
```

```text
Admitted handle form of the segment: at most 253 bytes, at least two labels separated by dots, each label 1 to 63 bytes of ASCII letters, digits or hyphen, neither starting nor ending with a hyphen, and the final label starting with an ASCII letter. The handle is ASCII-lowercased before resolution because DNS names are case-insensitive; no other normalization is applied.
```

```text
Admitted DID form of the segment, with a deliberate asymmetry between recognition and comparison. RECOGNITION is case-insensitive: is_did_shaped is applied to the ASCII-lowercased segment, so DID:PLC:TEST-JEFF is recognised as a DID-form link. COMPARISON is byte-equal on the segment ORIGINAL bytes against the signer DID, with no case folding and no substring match, carrying ADR-076 section 4 exact-token matching unchanged. Why the asymmetry: recognising an uppercased DID lets the refusal say link_different_did ("that is a DID, but not yours") instead of link_absent ("you have no Bluesky link"), which is the honest classification and is what the approved oracle "in capitals" row requires; and because the comparison keeps the original bytes, did:plc:abc still never verifies against did:plc:abcd or did:plc:ABC. So only the refusal CLASSIFICATION widens and verification does not, which is exactly why L4 still holds. Blessed 2026-12-01 against the built implementation in profile_subject, which recognises on the lowercased segment and stores ProfileSubject::Did(segment.to_string()); the handle form, by contrast, is stored lowercased, as its own constraint states.
```

```text
The authority states NO bound on how many social accounts a GitHub profile may carry, and the endpoint serves an unbounded array. DEVIATION (narrower by design): at most 64 entries are decoded, more is ApiShape (GitHub unavailable, nothing recorded); of the decoded entries at most the first 4 bsky.app profile links in server order are looked at, duplicates by normalized reference counted once. GitHub own UI cap is 4, so no real user is excluded.
```

```text
Unchanged bounds carried from the cited authority: the GitHub login rule of 1 to 39 ASCII letters, digits or hyphen not starting with a hyphen (ADR-085 section 3); the roughly 60 second GitHub profile staleness window (ADR-076 section 6); the 7-day signing freshness window (ADR-087 section 7); the 30-day re-check suggestion (ADR-085 section 5); the identity_link_checks table staying insert-only with its purge confined to identity forget.
```

```text
Scope bound: the repo-authority proof file .github/openlore-authority (ADR-087 section 3) and its RepoListed tier are untouched; retiring the bio fallback is a later Request; per-user GitHub OAuth and any indexer GitHub or proof capability stay out. The sameAs wire record (ADR-084) does not change: the proof source is a local observation and is never published.
```

```text
Federation bound (ADR-087 context): every input of the proof is public and anonymous-readable - GET /users/{login}, GET /users/{login}/social_accounts, com.atproto.identity.resolveHandle and the DID document - so any reader re-checks it with no signer token. A check is never published and a peer check never counts for you (ADR-085 section 8, unchanged).
```

```text
Test-time bound: every law below runs in the default suite inside the project default budgets; no infrastructure suite and no derogation is requested, because the two reads and the resolution are faked at the HTTP boundary by the existing FakeGithubAccounts and fake atproto resolver, which the acceptance tests already drive over loopback.
```

```text
Test substrate of the atproto side, as the authored oracle pins it at tests/acceptance/support/identity_links.rs: the CLI learns the resolver and directory base from OPENLORE_ATPROTO_DIRECTORY_BASE (one base for resolveHandle and the DID documents) and admits plain http to a loopback address only from OPENLORE_ALLOW_LOOPBACK_HTTP=1 in a debug build. Bounds: an unset base means the production endpoints; a set-but-blank base is refused; a non-loopback or non-https base under the production policy is refused by url_admissible before any connection; the loopback variable is refused outright by a release build. Both are read only in the CLI composition root beside IdentityLookup::guarded_for_cli. Production carries neither variable and keeps TransportPolicy::HttpsPublicOnly. This mirrors OPENLORE_GITHUB_API_BASE, which the same acceptance harness already uses for the GitHub side.
```

```text
Test-target selection fact, which the candidate reviewer F4 exposed as a hole: the acceptance targets of this workspace live in TWO manifests, not one - 101 [[test]] entries in crates/cli/Cargo.toml and 21 in crates/openlore-review-app/Cargo.toml - so no single package-level run reaches them all, and four retired-pin scenarios hid in the gap where the declared list named neither. Verified per target: review_app_repos_and_accounts, review_app_repos_and_accounts_imports and review_app_repos_and_accounts_several are registered in the review-app manifest, so cargo test -p openlore-review-app reaches them; review_app_identity_link_readers and viewer_linked_identity are registered in the cli manifest, so they need their own --test entry, since -p cli would run all 101. Both are now declared verification commands. The rule for anything added later: a new acceptance target is reachable only from the manifest that registers it, so declaring the oracle file is not declaring a way to run it.
```

##### Reuse

bio\_verdict

crates\/claim\-domain\/src\/identity\_link\.rs\:88

Reuse

```text
The fallback source itself does not change: the exact-token bio matcher stays the single owner of what a bio says about a DID, and review-domain keeps delegating to it (ADR-085 section 1 regression guardrail).
```

is\_did\_shaped

crates\/claim\-domain\/src\/identity\_link\.rs\:54

Reuse

```text
The DID form of a profile-link segment is DID-shaped by exactly the same rule as a bio token; a second shape rule would be a semantic duplicate of this one.
```

check\_link\_with\_social

crates\/claim\-domain\/src\/identity\_link\.rs\:641

Extend

```text
This is the one owner of what a fresh read decides about a link. It gained the second source and the proof source rather than a parallel social-accounts decider, so there stays exactly one place that turns reads into a ProvenLink. The extension landed under the name the design declared, check_link_with_social, replacing the bio-only check_link.
```

CheckVerdict

crates\/claim\-domain\/src\/identity\_link\.rs\:109

Extend

```text
The closed recorded-verdict set is the shared contract with the store and every reader; the three new outcomes are additive tokens on it, and Verified is left as one token so no authority site changes meaning.
```

ProofCheck

crates\/claim\-domain\/src\/identity\_link\.rs\:213

Extend

```text
It already carries what one check decided; the proof source belongs on it, not in a second value the callers would have to keep aligned.
```

RecheckUnreadable

crates\/claim\-domain\/src\/identity\_link\.rs\:892

Extend

```text
It is the existing owner of why a check decided and recorded nothing; a resolver outage is one more such reason, so fail-closed stays one rule.
```

recheck\_link

crates\/claim\-domain\/src\/identity\_link\.rs\:932

Extend

```text
The re-check already threads a second read as a closure; threading the social read and the resolver answers the same way keeps the read-decide-append shape the CLI verb and authority verify share.
```

check\_on\_profile

crates\/claim\-domain\/src\/identity\_link\.rs\:962

Extend

```text
A profile already read can prove but can no longer disprove a link; narrowing it here keeps scrape github free of extra requests without a second decision rule.
```

GithubPort

crates\/ports\/src\/lib\.rs\:583

Extend

```text
The one driven port for GitHub reads gains read_social_accounts; a separate port for one public GET under the same auth, rate budget and failure surface would split the capability table and the probe.
```

read\_account\_at

crates\/adapter\-github\/src\/lib\.rs\:405

Reuse

```text
The new read is another public /users/... GET with the same strict reshape, redirect policy, token path and rate-budget recording; a second request helper would duplicate the no-token-leak and redirect arms.
```

resolve\_identity

crates\/ports\/src\/identity\_resolve\.rs\:101

Reuse

```text
It already answers handle-to-DID and confirms it bidirectionally through the DID document, which is exactly the strength a proof needs; a new one-way resolve_handle port would be a weaker second authority on the same question.
```

guarded\_as

crates\/adapter\-atproto\-did\/src\/identity\_lookup\.rs\:40

Extend

```text
The CLI needs the same SSRF-guarded lookup under its own user agent; a guarded_for_cli constructor beside guarded and guarded_for_sign_in adds the caller name without a second client build (U-49 keeps every constructor guarded).
```

may\_sign

crates\/claim\-domain\/src\/authority\.rs\:205

Extend

```text
It is the single gate that mints a SigningPermit; the owner tier must read the same two sources as the person proof, so the rule stays in one place rather than diverging between the CLI and the review app.
```

OwnerProofRead

crates\/claim\-domain\/src\/authority\.rs\:66

Replace

```text
Once the gate reads two sources the old name OwnerBioRead stated something false, so it was replaced by OwnerProofRead { bio, social_accounts }, and SigningRefusal::BioNoLongerHolds by ProofNoLongerHolds. Measured footprint when declared: 10 files, 38 lines, 39 occurrences - claim-domain/src/authority.rs, openlore-review-app/src/routes/review.rs and routes/share.rs, review-domain/src/kpi.rs, src/share.rs and src/plans.rs, review-domain/tests/domain_contracts.rs and tests/page_contracts.rs, and the acceptance files tests/acceptance/review_app_core.rs and review_app_repos_and_accounts_core.rs. The replacement has landed, so this row names the new type.
```

identity\_link\_checks

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:104

Extend

```text
The insert-only check table is the right home for the proof source: one nullable column carried by the v10 head, which rewrites the table to widen the v7 verdict CHECK while preserving every row and its check_id, rather than a second table that readers would have to join.
```

check\_plainly

crates\/cli\/src\/render\/identity\.rs\:108

Extend

```text
It is the single plain-language owner of what a verdict means; it gained wording for the three new tokens and takes the proof source beside the verdict, with source_phrase and remediation_for beside it for the E14 line and the social-accounts remediation, and it keeps the retired tokens so historical rows still read. The landed name is check_plainly, which replaced the bio-only verdict_plainly.
```

bio\_verdict

crates\/review\-domain\/src\/ownership\.rs\:21

Reuse

```text
Its delegation to the pure bio matcher is unchanged and its property tests stay the ADR-085 section 1 regression guardrail.
```

BlueskyProfileRef

crates\/claim\-domain\/src\/identity\_link\.rs\:102

CreateNew

```text
No existing symbol parses or carries a bsky.app profile link: the bio matcher tokenizes prose, the URL evidence helpers only strip a github.com prefix, and claim-domain deliberately has no url dependency. Its own type is what makes a non-profile URL unrepresentable as a proof.
```

SocialAccount

crates\/claim\-domain\/src\/identity\_link\.rs\:116

CreateNew

```text
CORRECTED placement: SocialAccount is CREATED in claim_domain::identity_link and RE-EXPORTED from crates/ports/src/github.rs, beside the existing RepoFacts and RepoOwnerKind re-export precedent. It cannot live in ports: claim_domain::authority::OwnerProofRead names it, and claim-domain may not depend on ports. No port value carried a social-accounts entry before, and overloading PersonProfile would conflate a different endpoint response.
```

ProofSource

crates\/claim\-domain\/src\/identity\_link\.rs\:107

CreateNew

```text
No existing type names which source proved a link, and splitting Verified into two verdict tokens instead would change the meaning of every verdict-equals-Verified authority site.
```

BLUESKY\_LINK\_LIMIT

crates\/claim\-domain\/src\/identity\_link\.rs\:104

CreateNew

```text
No existing constant bounds per-check work against a third-party resolver; LISTING_PAGE_LIMIT bounds GitHub repo pages and means something else.
```

FakeGithubAccounts

crates\/test\-support\/src\/fake\_github\_accounts\.rs\:193

Extend

```text
The acceptance harness already serves /users/{login} and /user/{id} over loopback with its lie catalogue; the social-accounts route belongs in the same fake so one world drives both sources.
```

LinkCheck

crates\/ports\/src\/identity\_link\_check\.rs\:7

Extend

```text
The shape both check ports pass carries the optional proof source; a parallel value would have to be kept aligned with it.
```

github

crates\/cli\/src\/wiring\.rs\:30

Extend

```text
The one CLI composition root gains the lookup handle and keeps handing each verb the narrowest set, so identity list and the offline readers gain nothing.
```

check\_link

crates\/cli\/src\/verbs\/identity\_link\.rs\:5

Extend

```text
This verb already owns the read-decide-publish shell for linking; it gains the second read and the resolver closure rather than a second linking path.
```

recheck\_and\_record

crates\/cli\/src\/verbs\/identity\_verify\.rs\:77

Extend

```text
It is the one read-decide-append helper that identity verify, authority verify and the sign-time refresh of the signer own link all share, so threading the second source here reaches every caller at once.
```

observation\_of

crates\/cli\/src\/verbs\/identity\_reads\.rs\:24

Extend

```text
The shared read helpers already turn a strict account profile into the pure observation; they carry the social-accounts answer beside it rather than each verb assembling its own.
```

check\_link\_with\_social

crates\/openlore\-review\-app\/src\/routes\/github\_link\.rs\:19

Extend

```text
The link route already performs its own fresh read in the request; it gained the second source there, keeping the C-GDL-10 freshness rule in one place. It now consumes the two-source decision under its declared name.
```

may\_sign

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:9

Extend

```text
permit_for is the only production caller of the gate; the owner social-accounts read joins its existing per-request memo so a batch of suggestions still reads each account once.
```

read\_person\_by\_id

crates\/openlore\-review\-app\/src\/scan\.rs\:330

Extend

```text
The scan re-verification gate consumes the same two-source proof, so a user with no DID in the bio can still scan; it is the existing ADR-076 section 5 pipeline stage, not a new one.
```

check\_link\_with\_social

crates\/review\-domain\/src\/link\_plan\.rs\:12

Extend

```text
The link plan owns what the preview and the confirm show; its ProofGone refusal carries the new verdicts and the proof source, and it now consumes the two-source decision under its declared name.
```

ProofNoLongerHolds

crates\/review\-domain\/src\/kpi\.rs\:288

Extend

```text
The refusal-to-event mapping is exhaustive over the refusal variants, so it moved with the rename and emits proof_failed. This row names the landed variant, ProofNoLongerHolds.
```

scan\_identity\_link\_compose\_only\_via\_proven\_link

xtask\/src\/check\_arch\.rs\:2812

Extend

```text
The confinement rules for identity-link proof code already live here as pure classify plus scan pairs; the new bsky.app confinement rule and the extended readers and evidence allowlists belong beside them, not in a second checker.
```

supported\_version

crates\/adapter\-duckdb\/src\/probe\.rs\:49

Extend

```text
It is the single place that decides which store versions this binary may open, computed as the max of the migration heads; the v10 head is added there, otherwise the new binary refuses the store its own migration wrote.
```

schema\_v9

crates\/adapter\-duckdb\/src\/lib\.rs\:71

Extend

```text
The one migration chain declares each schema module and runs each head in order; v10 is appended beside v9 rather than opening a second chain.
```

OwnerProofRead

crates\/openlore\-review\-app\/src\/routes\/share\.rs\:256

Extend

```text
A second review-app route builds a permit through the same gate in its own checks, so the renamed input and refusal reached it; missing it would not have compiled.
```

OwnerProofRead

crates\/review\-domain\/src\/share\.rs\:399

Extend

```text
The share path exercises the gate in-crate; it moved with the rename.
```

OwnerProofRead

crates\/review\-domain\/src\/plans\.rs\:447

Extend

```text
The plan module builds a permit the same way for its own checks; it moved with the rename.
```

harness

crates\/cli\/Cargo\.toml\:133

Extend

```text
Acceptance targets are explicit [[test]] entries here; the new oracle needs its own name, path and harness entry beside the existing hundred.
```

render\_standing

crates\/viewer\-domain\/src\/linked\_identity\.rs\:152

Extend

```text
It is the one owner of the standing sentence a viewer person page shows; the E14 facts (numeric id, source phrase) belong in it rather than in a second renderer that could drift from the CLI wording.
```

bio\_proves

crates\/claim\-domain\/src\/identity\_link\.rs\:598

CreateNew

```text
No existing symbol answers the cheap-source question alone: bio_verdict returns the full four-way verdict, and an async root needs only the boolean to decide whether to spend a second read.
```

handles\_to\_resolve

crates\/claim\-domain\/src\/identity\_link\.rs\:608

CreateNew

```text
No existing symbol names the work a check will need before deciding; without it an async root would restate the precedence and the cap outside the pure core.
```

SocialAccount

crates\/ports\/src\/github\.rs\:399

Extend

```text
The port module gains the RE-EXPORT of claim_domain::identity_link::SocialAccount, beside the existing RepoFacts and RepoOwnerKind re-export, so the GithubPort trait can name the value in read_social_accounts without ports owning it and without claim-domain depending on ports. The type itself is created and owned in claim-domain, which authority::OwnerProofRead also names.
```

proof\_no\_longer\_holds\_page

crates\/review\-domain\/src\/views\/publish\.rs\:399

Replace

```text
The old name and sentence, bio_no_longer_holds_page, both stated something false once the gate reads two sources, so the page builder was replaced rather than patched around; it is the single owner of what this refusal says to the user, and the replacement has landed under the declared name.
```

needs\_reverifying\_message

crates\/review\-domain\/src\/views\/repos\.rs\:294

Extend

```text
It is the single owner of the sentence the repos step shows an account whose proof no longer holds; the two-source wording belongs in it, exactly as it belongs in proof_no_longer_holds_page, rather than in a second message that could drift from it.
```

resolution\_of

crates\/claim\-domain\/src\/identity\_link\.rs\:569

CreateNew

```text
The craft dedupe round hoisted the missing-answer rule into one pure owner, which is better than the design had it: a planned handle nobody resolved yields Unavailable, never a refusal, so no caller can disprove a link on a resolution nobody made. It replaces the per-caller lookup the gate decision described, and serves the publish gate and every request shell that cannot resolve lazily.
```

read\_in\_request

crates\/openlore\-review\-app\/src\/proof\_sources\.rs\:73

CreateNew

```text
No existing symbol owned the request-scoped two-source read loop; leaving it inline in each route would have restated the plan and the budget in two shells, which is what handles_to_resolve exists to prevent.
```

account\_check\_message

crates\/review\-domain\/src\/views\/queue\.rs\:257

Extend

```text
It owns what the queue says about an account whose latest check failed. Only its Failed arm changes; its NotReached arm is the OUTAGE wording and is already correct, so it stays byte-for-byte - blurring the two would lose the outage-versus-decision split at a user surface. Its doc comment claim that it "names the account, never its bio or the DID" is already false and migrates with the sentence.
```

skipped\_repo\_message

crates\/review\-domain\/src\/views\/queue\.rs\:291

Extend

```text
It owns why a chosen repo was skipped; its AccountUnverified arm gives the reason and the fix, both bio-only today.
```

NeedsReverify

crates\/review\-domain\/src\/views\/queue\.rs\:740

Extend

```text
FOUND BY SWEEP, not named in the finding: the GithubStep::NeedsReverify alert is a fourth bio-only proof-gone sentence. Its existing "(or, if that account changed hands, link your own)" clause is about a different case, not a second source, so it is not partially migrated.
```

link\_not\_published\_reason

crates\/review\-domain\/src\/views\/github\.rs\:410

Extend

```text
It owns why a link was not published. Only its ProofGone arm changes; its NotProven arm is already source-neutral ("Your GitHub profile did not prove this link when you confirmed it") and stays as it is, so nobody should "fix" it.
```

github\_page

crates\/review\-domain\/src\/views\/github\.rs\:201

Extend

```text
FOUND BY SWEEP and outside the refusal rule, which is why both the finding and my own wording rule missed it: this is the INSTRUCTIONS page, not a refusal, and it is the most user-visible wrong sentence in the feature.
```

check\_bio

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:278

Extend

```text
It is the one place the onboarding Verify decides, so the two-source decider replaces the bio-only one here rather than in a parallel handler; its admission, listing and attempt logic is untouched.
```

listings\_for\_moves

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:256

Extend

```text
It gates a BR-RRA-5 move on the same proof, so leaving it bio-only would make a move depend on a different rule than the verify that precedes it.
```

unverify\_if\_listed

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:417

Reuse

```text
Unchanged on purpose: its disproves_ownership predicate already excludes GithubUnavailable, so once the shared decider maps every outage to that variant, an outage can no longer un-verify an account. The safety comes from the decider, not from a new check here.
```

OwnershipRefusal

crates\/review\-domain\/src\/views\/github\.rs\:86

Extend

```text
The ownership-verify notice renders the three bio-only variants; its sentences must name both sources, because the variant cannot say which source failed.
```

##### Impact

pure\-core\-module

crates\/claim\-domain\/src\/identity\_link\.rs\:254

Changed

```text
Home of the link reference carrier, the admission rules, the two-source decision, the proof source and the three new verdict tokens.
```

pure\-core\-module

crates\/claim\-domain\/src\/authority\.rs\:205

Changed

```text
The owner-tier gate reads both sources: OwnerProofRead replaces OwnerBioRead and ProofNoLongerHolds replaces BioNoLongerHolds.
```

port\-value

crates\/ports\/src\/github\.rs\:297

Changed

```text
SocialAccount is added as a port value beside the account profile types.
```

port\-trait

crates\/ports\/src\/lib\.rs\:583

Changed

```text
GithubPort gains read_social_accounts(login).
```

port\-value

crates\/ports\/src\/identity\_link\_check\.rs\:30

Migrated

```text
LinkCheck gains the nullable proof source the v10 row carries; every producer and consumer of the row moves with it.
```

driven\-adapter

crates\/adapter\-github\/src\/lib\.rs\:404

Changed

```text
One new request method for GET /users/{login}/social_accounts through the existing reshape, redirect and rate-budget path.
```

driven\-adapter

crates\/adapter\-atproto\-did\/src\/identity\_lookup\.rs\:54

Changed

```text
A guarded_for_cli constructor so the CLI root wires the same SSRF-guarded lookup under its own user agent.
```

driven\-adapter

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:104

Migrated

```text
Migration v10 rewrites the table to widen the v7 verdict CHECK and carries the nullable proof_source column; INSERT_CHECK_SQL writes it, LATEST_CHECKS_SQL selects it in both projections, and decode_check reads it as Option<ProofSource>. Every pre-existing row keeps its own check_id, so the latest-check tie-break is unchanged, and the unknown-token refusal is unchanged.
```

composition\-root

crates\/cli\/src\/wiring\.rs\:108

Changed

```text
The CLI root wires IdentityLookupPort; the capability stays off identity list and off every offline reader.
```

driving\-verb

crates\/cli\/src\/verbs\/identity\_link\.rs\:70

Changed

```text
The effect shell reads social accounts when the bio does not prove, resolves handles through the port and records the source.
```

driving\-verb

crates\/cli\/src\/verbs\/identity\_verify\.rs\:109

Changed

```text
recheck_and_record threads the social read and the resolver; authority verify and the sign-time refresh inherit it unchanged.
```

driving\-verb

crates\/cli\/src\/verbs\/identity\_reads\.rs\:24

Changed

```text
observation_of and the shared read helpers carry the social-accounts answer alongside the profile.
```

driving\-verb

crates\/cli\/src\/verbs\/scrape\_github\.rs\:197

UnchangedCompatible

```text
It keeps calling check_on_profile with the profile it already read; the narrowed rule means it records only proofs, never refusals, and it asks GitHub for nothing more.
```

renderer

crates\/cli\/src\/render\/identity\.rs\:85

Changed

```text
Plain wording for the three new tokens and the source phrase; the retired tokens keep their wording for historical rows.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/github\_link\.rs\:161

Changed

```text
The link route reads both sources in the request and shows the new refusals.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:518

Changed

```text
permit_for adds the owner social-accounts read to its per-request memo and passes OwnerProofRead to may_sign.
```

background\-task

crates\/openlore\-review\-app\/src\/scan\.rs\:330

Changed

```text
The scan re-verification gate consumes the two-source proof so a user with no DID in the bio can still scan.
```

application\-plan

crates\/review\-domain\/src\/link\_plan\.rs\:131

Changed

```text
The link plan and its ProofGone refusal carry the new verdicts and the proof source.
```

kpi\-mapping

crates\/review\-domain\/src\/kpi\.rs\:288

Migrated

```text
The refusal-to-event mapping follows the renamed refusal; the emitted label becomes proof_failed.
```

acceptance\-support

crates\/test\-support\/src\/fake\_github\_accounts\.rs\:193

Changed

```text
A /users/{login}/social_accounts route and its lie catalogue (absent, generic provider, other DID, unresolvable handle, 403, oversize list).
```

acceptance\-support

crates\/test\-support\/src\/fake\_atproto\.rs\:1000

UnchangedCompatible

```text
It already serves com.atproto.identity.resolveHandle and the DID document with a disowning-document arm; the new oracle drives the existing routes.
```

architectural\-check

xtask\/src\/check\_arch\.rs\:2812

Changed

```text
A new rule confines the bsky.app host and /profile/ path literals to the pure core, and the existing readers rule gains IdentityLookupPort for identity list.
```

build\-metadata

crates\/cli\/Cargo\.toml\:133

Changed

```text
Acceptance targets in this workspace are explicit [[test]] entries in this manifest (100 of them today, each with name, path and harness), so the new oracle tests/acceptance/github_proof_social_accounts.rs needs its own entry before cargo test --test github_proof_social_accounts can run. The CLI already depends on adapter-atproto-did, so no dependency or lock change is needed.
```

durable\-authority

docs\/product\/architecture\/ADR\-ADR\-002\.md\:1

Changed

```text
The new Proposed ADR, in the nwdes-owned series beside ADR-ADR-001.md, states the two-source proof, supersedes the bio-only proof of ADR-076 section 4 in prose and states the additive amendments to ADR-085, ADR-087 and ADR-089; their docs/adrs files stay unchanged. Cite it by this path: its bare key ADR-002 would collide with docs/adrs/ADR-002, the DID-derived-key ADR.
```

driven\-adapter

crates\/adapter\-duckdb\/src\/probe\.rs\:49

Changed

```text
supported_version gains the v10 head, so the new binary accepts the store its own migration writes.
```

driven\-adapter

crates\/adapter\-duckdb\/src\/lib\.rs\:148

Changed

```text
mod schema_v10 is declared and schema_v10::run_migration is appended to the chain after v9.
```

driven\-adapter

crates\/adapter\-duckdb\/src\/schema\_v10\.rs\:1

Changed

```text
NEW file beside schema_v9.rs: the v10 head that adds the nullable proof_source column to identity_link_checks and registers version 10. It REBUILDS the table rather than adding a column, because the v7 DDL pins the verdict vocabulary in a CHECK (verdict IN (...)) constraint, this design adds three verdicts to it, and DuckDB can neither drop nor alter a CHECK - so widening it means writing the table again. Every row is carried over WITH ITS OWN check_id, so the insert-only history is unchanged (same rows, same ids, same order, one NULL source column added) and latest_checks, which breaks ties on check_id, still decides exactly as before. Load-bearing twice: it is why the older-reader story is about the schema VERSION and not about a lost row, and it is what T5 exercises on the real store. Authorized through the adapter-duckdb lib.rs and identity_link_checks.rs targets; it has no reuse row of its own because nwdes can only resolve a locator in a file that already exists.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/share\.rs\:256

Migrated

```text
Rename site: OwnerBioRead and BioNoLongerHolds occur here (4 lines) and must move or the crate does not compile.
```

application\-plan

crates\/review\-domain\/src\/share\.rs\:399

Migrated

```text
Rename site (2 lines).
```

application\-plan

crates\/review\-domain\/src\/plans\.rs\:447

Migrated

```text
Rename site (2 lines).
```

crate\-test

crates\/review\-domain\/tests\/domain\_contracts\.rs\:49

Migrated

```text
Rename site (2 lines) in a crate test the default suite runs; covered by cargo test -p review-domain.
```

crate\-test

crates\/review\-domain\/tests\/page\_contracts\.rs\:35

Migrated

```text
Rename site (2 lines) in a crate test the default suite runs; covered by cargo test -p review-domain.
```

acceptance\-oracle

tests\/acceptance\/review\_app\_core\.rs\:1

Migrated

```text
Rename site (2 lines) in an existing acceptance file owned by the acceptance designer; it must move with the refusal variant or the target does not compile.
```

acceptance\-oracle

tests\/acceptance\/review\_app\_repos\_and\_accounts\_core\.rs\:1

Migrated

```text
Rename site (6 lines) in an existing acceptance file owned by the acceptance designer; it must move with the refusal variant or the target does not compile.
```

renderer

crates\/viewer\-domain\/src\/linked\_identity\.rs\:152

Changed

```text
E14 surface: the shown line gains the numeric GitHub id and the proving source phrase; a pre-v10 check carries no source, so that line stays as it reads today.
```

composition\-root

crates\/adapter\-http\-viewer\/src\/lib\.rs\:118

UnchangedCompatible

```text
Holds the same IdentityLinkCheckReadPort as every other reader and constructs no LatestCheck, so the added optional field flows through unchanged; no separate viewer read adapter exists.
```

pure\-core\-module

crates\/claim\-domain\/src\/identity\_link\.rs\:491

Changed

```text
suggests_recheck matches LinkStanding::Associated { checked_at }; the added field changes that arm. Behaviour is unchanged: the re-check hint still depends only on the age.
```

acceptance\-oracle

tests\/acceptance\/identity\_link\.rs\:140

Migrated

```text
MISSED in the earlier closure and found during craft: a third acceptance migration site, owned by the acceptance designer, where three scenarios fail as the DECLARED consequence of this design rather than as defects. no_link_is_made_unless_the_bio_names_jeffs_exact_did (line 140) tables Verdict::NoBio and Verdict::DidMissing as expected outcomes, and once_jeffs_bio_stops_naming_his_did_his_link_shows_the_proof_gone_and_stays_published (line 942) asserts Shown::ProofGone(Verdict::DidMissing); both tokens are retired by the additive-token decision, because a person link check now reads the social accounts when the bio does not prove and records link_absent instead, so each expectation migrates to the social-accounts outcome. opening_a_store_made_before_identity_links_keeps_everything_already_in_it (line 726) extends its expected migration heads with [7, 8, 9] and must now extend them with [7, 8, 9, 10], because the proof_source column is migration v10. No production behaviour is in question here: the S1 oracle is GREEN and these three expectations state the OLD contract. Recorded as an impact row only, exactly as the other two acceptance migration sites are: the file is acceptance-owned, never a crafter target, so it takes no target, reuse or agreement row, and it is already run by the declared verification command cargo test --test identity_link --test identity_link_core --test identity_link_readers.
```

acceptance\-oracle

tests\/acceptance\/identity\_link\_readers\.rs\:150

Migrated

```text
The second reader-side acceptance migration site, with TWO distinct causes. CAUSE 1, a token swap already applied by the acceptance designer: a_strangers_disproved_link_to_jeffs_account_never_displaces_jeff (line 150) now expects Verdict::LinkAbsent where it expected a retired token, per the additive-token decision. CAUSE 2, a PROMISE RETIREMENT, stated explicitly rather than migrated quietly: reading_a_person_shows_their_link_has_lost_its_proof_at_no_extra_github_cost (line 855) and reading_a_renamed_account_refreshes_its_link_once (line 943) both promise that a person-page read DISPROVES a link and records the check - they drop the bio and then expect Shown::ProofGone. The accepted check_on_profile narrowing retires exactly that promise: a profile already in hand may still PROVE a link through its bio but can no longer DISPROVE one, because the second source was not read, so nothing is recorded and the standing is unchanged. Neither scenario is deleted; the per-scenario disposition is below.
```

pure\-core\-module

crates\/claim\-domain\/src\/authority\.rs\:218

Changed

```text
may_sign decides over the resolutions as well as the two reads; social_accounts_name alone no longer answers the social question, and its doc comment claim that the gate has no resolver stops being true.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:518

Changed

```text
permit_for gains the resolution step and its per-request memo; the resolver is app.identity, already wired for sign-in, so no new capability enters the root.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/share\.rs\:256

Changed

```text
The share path builds a permit through the same gate, so it supplies the same resolutions or Unfinished; it must not be left on a DID-only reading that would diverge again.
```

renderer

crates\/review\-domain\/src\/views\/publish\.rs\:393

Migrated

```text
The page names BOTH sources and offers the social-accounts remediation first, consistent with the B6 and Y4 wording facts: it says the account neither names the DID in its bio nor lists a Bluesky link that resolves to it, and asks the user to add their Bluesky profile link to the GitHub social accounts (or to put the DID back in the bio while that fallback stands). It never asks the user to strip a share query or a fragment from the link they pasted, and it never says the handle does not exist when a handle merely failed to resolve.
```

renderer

crates\/review\-domain\/src\/views\/repos\.rs\:294

Migrated

```text
Same two-source wording rule as crates/review-domain/src/views/publish.rs: the message names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation first, asking the user to add their Bluesky profile link to the GitHub social accounts, or to put the DID back in the bio while that fallback stands. It never asks the user to strip a share query or a fragment from the link they pasted, and it never says a handle does not exist when a handle merely failed to resolve. Its caller at line 362 renders it unchanged; the pin that passes on the old sentence migrates with it.
```

http\-route

crates\/openlore\-review\-app\/src\/proof\_sources\.rs\:73

Changed

```text
NEW module owning the request loop for the publish and share paths: it computes the handles_to_resolve plan, resolves each planned handle through the already-wired lookup, memoizes per request, and passes bio, social accounts and resolutions into OwnerProofRead, so an outage or a missing answer reaches the gate as Unfinished rather than as a refusal.
```

renderer

crates\/review\-domain\/src\/views\/queue\.rs\:261

Migrated

```text
Failed arm: "Your DID is not in the bio of github.com/{login}, so its repos were not read and its suggestions are hidden. Put your DID back, then verify." Same two-source wording rule as crates/review-domain/src/views/publish.rs and views/repos.rs: it names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, asking the user to add their Bluesky profile link to the GitHub social accounts, or to put the DID back in the bio while that fallback stands. It never asks the user to strip a share query or a fragment from the link they pasted, and it never says a handle does not exist when a handle merely failed to resolve. The NotReached arm beside it is unchanged.
```

renderer

crates\/review\-domain\/src\/views\/queue\.rs\:299

Migrated

```text
AccountUnverified arm: the reason "its account's bio no longer holds your DID" and the fix "Put your DID back, then verify." Same two-source wording rule as crates/review-domain/src/views/publish.rs and views/repos.rs: it names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, asking the user to add their Bluesky profile link to the GitHub social accounts, or to put the DID back in the bio while that fallback stands. It never asks the user to strip a share query or a fragment from the link they pasted, and it never says a handle does not exist when a handle merely failed to resolve.
```

renderer

crates\/review\-domain\/src\/views\/queue\.rs\:744

Migrated

```text
NeedsReverify alert: "Your DID is no longer in github.com/{login}'s bio, so we didn't scan ... put your DID back in the bio (or, if that account changed hands, link your own), then verify." Same two-source wording rule as crates/review-domain/src/views/publish.rs and views/repos.rs: it names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, asking the user to add their Bluesky profile link to the GitHub social accounts, or to put the DID back in the bio while that fallback stands. It never asks the user to strip a share query or a fragment from the link they pasted, and it never says a handle does not exist when a handle merely failed to resolve. The changed-hands clause is kept, since it names a case the two-source rule does not.
```

renderer

crates\/review\-domain\/src\/views\/github\.rs\:426

Migrated

```text
ProofGone arm: "The proof is gone: your GitHub bio no longer names your DID. Put it back, then press Publish this link for a fresh preview." Same two-source wording rule as crates/review-domain/src/views/publish.rs and views/repos.rs: it names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, asking the user to add their Bluesky profile link to the GitHub social accounts, or to put the DID back in the bio while that fallback stands. It never asks the user to strip a share query or a fragment from the link they pasted, and it never says a handle does not exist when a handle merely failed to resolve.
```

renderer

crates\/review\-domain\/src\/views\/github\.rs\:219

Migrated

```text
The "Prove your GitHub account is yours" paragraph still reads "Add this exact DID anywhere in the bio of your GitHub profile ... Then enter your GitHub username and press Verify", which tells every NEW user to do exactly what promise P1 removes - no raw DID in the bio. The primary instruction becomes the social-accounts link: add your Bluesky profile link (https://bsky.app/profile/<your handle or DID>) to your GitHub profile social accounts, then enter your GitHub username and press Verify; the DID-in-bio instruction stays named as the fallback that still works while it stands. The copyable DID block stays, because the bio fallback and the DID-form link both need it.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:290

Changed

```text
check_bio decides with prove_ownership_from_sources over the reads proof_sources::read_in_request collected; the bio-only call is gone.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:260

Changed

```text
listings_for_moves proves through the same shared decider, so a move and the verify before it agree.
```

http\-route

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:417

UnchangedCompatible

```text
unverify_if_listed keeps its predicate and its call site; it becomes outage-safe because the decider now returns GithubUnavailable for every unreadable outcome, and that variant is not in disproves_ownership.
```

renderer

crates\/review\-domain\/src\/views\/github\.rs\:87

Migrated

```text
Ownership-verify notice, three strings: DidMissing at :87, NoBio at :91, DifferentDid at :95. Two-source wording rule: the sentence names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, with the bio named as the fallback that still stands. Never asks the user to strip a share query or a fragment, never says a handle does not exist when a handle merely failed to resolve.
```

renderer

crates\/review\-domain\/src\/views\/github\.rs\:483

Migrated

```text
Publish-preview refusal, three strings: DidMissing at :483, NoBio at :487, DifferentDid at :491. Two-source wording rule: the sentence names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, with the bio named as the fallback that still stands. Never asks the user to strip a share query or a fragment, never says a handle does not exist when a handle merely failed to resolve.
```

renderer

crates\/review\-domain\/src\/views\/github\.rs\:272

Migrated

```text
Account-list line: "unverified: put your DID back in its bio, then press Verify again". Two-source wording rule: the sentence names BOTH sources - the account neither names the DID in its bio nor lists a Bluesky link that resolves to it - and offers the social-accounts remediation FIRST, with the bio named as the fallback that still stands. Never asks the user to strip a share query or a fragment, never says a handle does not exist when a handle merely failed to resolve.
```

##### Agreement

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:104

Producer

Migrated

```text
The insert writes the token and the source. Migration v10 does not ALTER the table: it rewrites it to widen the v7 verdict CHECK, carrying every existing row over with its own check_id and a NULL source, so existing rows stay valid and the insert-only history is preserved.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:119

Consumer

Migrated

```text
decode_check reads the new column as Option and keeps refusing an unknown token loudly, naming it.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/ports\/src\/identity\_link\_check\.rs\:30

Consumer

Migrated

```text
LinkCheck is the shape both ports pass; it carries the optional source.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/claim\-domain\/src\/identity\_link\.rs\:445

Consumer

Migrated

```text
CORRECTED: standing is NOT unchanged. LatestCheck gains proof_source: Option<ProofSource> and link_view carries it into LinkStanding::Associated { checked_at, proof_source }, because the E14 surfaces must print which source proved the link. What IS unchanged is the DECIDING logic: the three new verdicts are accepted as non-Verified, so which check decides, which link is associated and when an account reads Contested are exactly as before.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/claim\-domain\/src\/authority\.rs\:470

Consumer

UnchangedCompatible

```text
Person and owner authority test verdict equals Verified; a new non-Verified token grants nothing and needs no change.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/cli\/src\/render\/identity\.rs\:85

Consumer

Migrated

```text
The renderer must say something plain for every token it can read, new and retired.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

an openlore binary older than v10 opening a v10 store

Consumer

Incompatible

```text
It never reaches the identity read: probe_schema_version refuses the store at open with StorageSchemaMismatch because the observed version exceeds its supported_version. Within one version, decode_check still refuses an unrecognised token loudly instead of deciding. Downgrades are out of scope and nothing silently misreads a verdict.
```

GitHub REST GET \/users\/\{login\}\/social\_accounts response\: an array of \{provider\, url\}

https\:\/\/api\.github\.com\/users\/\{login\}\/social\_accounts

Producer

UnchangedCompatible

```text
A public anonymous endpoint we only start reading; GitHub serves a Bluesky link either as provider bluesky or as generic, and the decision reads the URL, not the slug.
```

GitHub REST GET \/users\/\{login\}\/social\_accounts response\: an array of \{provider\, url\}

crates\/adapter\-github\/src\/lib\.rs\:404

Consumer

Migrated

```text
The adapter decodes it strictly: a non-array body or more than 64 entries is ApiShape, which fails closed as GitHub unavailable.
```

GitHub REST GET \/users\/\{login\}\/social\_accounts response\: an array of \{provider\, url\}

crates\/test\-support\/fixtures\/github\/users\_social\_accounts\.json

Producer

Migrated

```text
The recorded fixture the required CI contract test decodes, standing in for the live endpoint exactly as users_profile.json does.
```

com\.atproto\.identity\.resolveHandle plus the DID document alsoKnownAs back\-check

the configured handle resolver and PLC directory

Producer

UnchangedCompatible

```text
A public endpoint the review app and indexer already consume; no shape change is asked of it.
```

com\.atproto\.identity\.resolveHandle plus the DID document alsoKnownAs back\-check

crates\/adapter\-atproto\-did\/src\/identity\_lookup\.rs\:99

Consumer

UnchangedCompatible

```text
resolve_identity is consumed as it stands; only a new caller appears.
```

claim\_domain\:\:authority\:\:may\_sign signature and SigningRefusal variants

crates\/claim\-domain\/src\/authority\.rs\:205

Producer

Migrated

```text
The gate takes OwnerProofRead, whose Proof arm now carries the bio, the social accounts AND the resolution results for the handles handles_to_resolve planned, and returns ProofNoLongerHolds only when every planned handle decided and none proved; an unavailable or missing answer is Unfinished.
```

claim\_domain\:\:authority\:\:may\_sign signature and SigningRefusal variants

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:522

Consumer

Migrated

```text
The only production caller; it mints the permit from its own fresh reads in the same request.
```

claim\_domain\:\:authority\:\:may\_sign signature and SigningRefusal variants

crates\/review\-domain\/src\/kpi\.rs\:288

Consumer

Migrated

```text
The refusal-to-KPI mapping is exhaustive over the variants and moves with the rename.
```

claim\_domain\:\:authority\:\:may\_sign signature and SigningRefusal variants

crates\/review\-domain\/src\/share\.rs\:427

Consumer

Migrated

```text
The share path builds a permit the same way in its own checks; the renamed input reaches it.
```

org\.openlore\.claim sameAs identity\-link wire record \(ADR\-084\)

crates\/claim\-domain\/src\/identity\_link\.rs\:295

Producer

UnchangedCompatible

```text
Subject, predicate, object and both evidence URIs are untouched: the proof source is a local observation and is never published, so no federated reader sees a new field.
```

org\.openlore\.claim sameAs identity\-link wire record \(ADR\-084\)

crates\/claim\-domain\/src\/identity\_link\.rs\:423

Consumer

UnchangedCompatible

```text
project decides what a link is from the same fields; a peer record from an older or newer peer still projects identically.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-duckdb\/src\/probe\.rs\:49

Consumer

Migrated

```text
supported_version is the max of the migration heads and decides which stores this binary may open; without the v10 head the new binary would refuse the store its own migration just wrote.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-duckdb\/src\/lib\.rs\:148

Producer

Migrated

```text
The migration chain runs each head in order; v10 is appended after schema_v9::run_migration, and the new module is declared beside schema_v9.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:33

Consumer

Migrated

```text
LATEST_CHECKS_SQL selects no proof_source today, so without this the column would be written and never read: the source must appear in both the inner projection and the outer SELECT, beside verdict and inside the same recency window.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-http\-viewer\/src\/lib\.rs\:118

Consumer

UnchangedCompatible

```text
The viewer reads checks through the SAME IdentityLinkCheckReadPort implemented by adapter-duckdb - there is no separate viewer read adapter. It threads the rows into link_view and constructs no LatestCheck, so the added field reaches it without a change here; the rendering change lives in viewer-domain.
```

claim\_domain\:\:authority\:\:may\_sign signature and SigningRefusal variants

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:518

Consumer

Migrated

```text
permit_for is the request shell that must now resolve: it computes handles_to_resolve plan from the fresh owner profile and social accounts, resolves each planned handle through the IdentityLookupPort the app already wires for sign-in, memoizes those answers per request beside its existing read memo, and passes them into OwnerProofRead. It adds no new port and no new wiring.
```

review\_domain\:\:ownership\:\:prove\_ownership\_from\_sources\, the two\-source owner decider

crates\/review\-domain\/src\/ownership\.rs\:157

Producer

UnchangedCompatible

```text
Already shipped and already correct: it tries the bio, falls through to check_link_with_social for the social source, maps every unreadable outcome to GithubUnavailable and returns the decided bio refusal otherwise. The verify route only has to start calling it.
```

review\_domain\:\:ownership\:\:prove\_ownership\_from\_sources\, the two\-source owner decider

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:290

Consumer

Migrated

```text
THE defect this round repairs: the last consumer still on the bio-only prove_ownership, so the onboarding Verify was the one proof path that never looked for a Bluesky link.
```

review\_domain\:\:ownership\:\:prove\_ownership\_from\_sources\, the two\-source owner decider

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:260

Consumer

Migrated

```text
The second consumer on the bio-only decider, gating a BR-RRA-5 move.
```

##### Not applicable

None.

##### Boundaries

```text
The openlore CLI binary (openlore identity link github <login> [--yes], openlore identity verify [--did|--github], openlore authority verify) and the review-app HTTP routes (the GitHub link route and the publish preview/confirm routes)
```

###### Driven ports

```text
GithubPort: read_account(login), read_person_by_id(id), read_social_accounts(login)
```

```text
IdentityLookupPort: resolve_identity(handle) for handle-to-DID, bidirectionally confirmed
```

```text
IdentityLinkCheckWritePort: record_check (insert only); IdentityLinkCheckReadPort: latest_checks
```

```text
ClockPort: checked_at
```

```text
adapters depend on ports, ports depend on claim-domain, claim-domain depends on nothing; no adapter depends on another adapter; each composition root wires its own adapters (CLI gains IdentityLookupPort, the review app already holds it, the indexer gains neither GithubPort nor any proof capability)
```

###### Failures

####### B1

```text
GET /users/{login} fails: 403 rate limit, 401, 5xx, transport error, or a body naming no account
```

Indeterminate

```text
the GitHub could not be read line naming the reason, no new check row, unchanged standing, no permit (unchanged ADR-085 section 4)
```

####### B2

```text
GET /users/{login}/social_accounts fails, or its body is not an array of at most 64 {provider, url} entries
```

Indeterminate

```text
the same could-not-be-read line, no check row, no permit; the bio verdict already computed is discarded rather than recorded
```

####### B3

```text
the handle resolver or the DID directory is unavailable while a handle still had to be resolved
```

Indeterminate

```text
a line naming the resolution as unavailable and offering the DID form of the link, no check row, no permit
```

####### B4

```text
the resolver answers that no account holds the handle, or the DID document does not name its own DID, does not list at://<handle>, or declares no #atproto_pds service - every one of these is IdentityLookupError::NotFound
```

Refusal

```text
one recorded check with verdict handle_unresolved, worded as the handle not resolving to a usable Bluesky account rather than as the handle not existing; the published link stays published and is never retracted
```

####### B5

```text
a bsky.app link resolves or names a DID other than the signer, and no source names the signer
```

Refusal

```text
one recorded check with verdict link_different_did
```

####### B6

```text
the profile carries no bsky.app profile link among the entries read, and the bio does not name the signer - a link refused only for its query string or fragment is not this case, because both are stripped before admission
```

Refusal

```text
one recorded check with verdict link_absent and a message naming the social-accounts field and the four-link limit; the message never asks the user to remove a share query or a fragment from the link they pasted
```

####### B7

```text
the account is gone under its login and under its number
```

Refusal

```text
one recorded check with verdict account_not_found (unchanged)
```

####### B8

```text
the review-app owner proof reads succeed but neither source names the signer DID
```

Refusal

```text
ProofNoLongerHolds: the account is marked unverified, pending suggestions hide by derivation, nothing is published or deleted, and the KPI label is proof_failed
```

####### B9

```text
the review-app owner proof reads cannot finish
```

Indeterminate

```text
Unfinished: nothing changes, no claim record is created, and the card stays as it was (unchanged ADR-089 AC-010.3)
```

####### B10

```text
at publish or share, a handle the plan named could not be resolved - the resolver was unavailable, or the request shell supplied no answer for it
```

Indeterminate

```text
SigningRefusal::Unfinished: no permit, no claim record, the account is NOT marked unverified, the stored status and the card are unchanged, and the user is told the check could not be finished (unchanged ADR-089 AC-010.3)
```

####### B11

```text
at publish or share, every planned handle resolved and neither source named the signer DID
```

Refusal

```text
ProofNoLongerHolds: the account is marked unverified, pending suggestions hide by derivation, nothing is published or deleted, the KPI label is proof_failed, and the page names BOTH sources and the social-accounts remediation
```

##### Observations

```text
The recorded verdict token of one proof check, as identity list, identity verify and the reader rules read it
```

CheckVerdict

```text
which of several bsky.app links proved it, the handle behind a resolved DID, and how many resolutions the check cost
```

```text
The proof source of one recorded check
```

Option\<ProofSource\>

```text
a pre-v10 row whose source was never recorded from a row whose source is genuinely unknown; both read None
```

```text
The standing one link shows in identity list, in identity verify and on a viewer person page: one line naming the DID, the account by login AND by numeric GitHub id, which source proved it, and the check age
```

LinkStanding \+ Option\<ProofSource\>

```text
a social-accounts link that was removed from one that never existed (both read ProofGone(link_absent)); which of several Bluesky links proved it; and, on a pre-v10 row, which source proved it, since the line then carries no source phrase
```

```text
The refusal line a CLI verb or a review-app route shows
```

String

```text
which non-matching link was found first beyond the named verdict, and whether a handle resolved slowly or quickly
```

```text
The GitHub and atproto request count of one check, as the fake HTTP boundary records the request paths
```

Vec\<String\>

```text
a profile GitHub served up to 60 seconds stale from a current one (ADR-076 section 6, unchanged)
```

##### Equality

the proof observations \(verdict\, proof source\)

```text
Two GitHub profiles are proof-equal for one DID exactly when they yield the same verdict and the same proof source. Different bios, different link order and extra non-matching links are not distinctions as long as the same source names the DID.
```

bluesky\_profile\_ref

```text
Two URL strings are equal exactly when they parse to the same BlueskyProfileRef. Scheme, a www. prefix, host letter case, one trailing slash, and the whole query string and fragment are not distinctions (the last two are stripped before admission). The segment letter case IS a distinction for the DID form (byte equality, ADR-076 section 4) and is NOT one for the handle form (ASCII-lowercased).
```

##### Constructors

bluesky\_profile\_ref

fn bluesky\_profile\_ref\(url\: \&str\) \-\> Option\<BlueskyProfileRef\>

bluesky\_links\_of

fn bluesky\_links\_of\(accounts\: \&\[SocialAccount\]\) \-\> Vec\<BlueskyProfileRef\>

check\_link\_with\_social

fn check\_link\_with\_social\<E\>\(author\: \&Did\, observation\: \&GithubObservation\, social\: SocialRead\<E\>\, resolve\: impl FnMut\(\&str\) \-\> HandleResolution\) \-\> Result\<ProofCheck\, RecheckUnreadable\<E\>\>

SocialRead

enum SocialRead\<E\> \{ NotNeeded\, Accounts\(Vec\<SocialAccount\>\)\, Unreadable\(E\) \}

HandleResolution

enum HandleResolution \{ Did\(String\)\, NoAccount\, Unavailable\(String\) \}

ProofSource

enum ProofSource \{ Bio\, SocialAccounts \}

OwnerProofRead

enum OwnerProofRead\<\'a\> \{ Proof \{ bio\: Option\<\&\'a str\>\, social\_accounts\: \&\'a \[SocialAccount\]\, resolutions\: \&\'a \[\(String\, HandleResolution\)\] \}\, Unfinished \}

bio\_proves

fn bio\_proves\(observation\: \&GithubObservation\, signer\: \&str\) \-\> bool

handles\_to\_resolve

fn handles\_to\_resolve\(observation\: \&GithubObservation\, accounts\: \&\[SocialAccount\]\, signer\: \&str\) \-\> Vec\<String\>

##### Laws

###### L1

```text
A verified verdict always names a source that named the signer DID on this very check: no source naming it, never Verified.
```

Invariant

Domain

claim\-domain\:\:identity\_link\:\:check\_link\_with\_social

###### Treatment

Broad

###### Generator

```text
bio in {names the signer, names another DID, holds no DID, absent} x social accounts: 0 to 5 entries over {bsky DID form naming the signer, bsky DID form naming another, bsky handle form, a non-bsky URL} x resolver answers in {the signer DID, another DID, no account}
```

5 entries\, 256 cases

proptest default seed\, failures persisted to the crate \.proptest\-regressions file

###### Must include

```text
a bio naming no DID with a handle link resolving to the signer; a bio naming the signer with every link naming another DID; a DID-form link whose segment is the signer DID extended by one character
```

one check\, at most one social read\, at most 4 resolutions

```text
proptest shrinking on the entry list and the answer list
```

```text
the expected verdict is computed from the generated world by a reference predicate (did the bio hold the DID as an exact token, or did any of the first four bsky links name it) written independently of the decision function
```

```text
a profile whose bio names no DID and whose only bsky link resolves to another DID returns Verified
```

###### Evidence

None.

###### L2

```text
bluesky_profile_ref is canonical, total and idempotent, and the strip is ordered: for every candidate that passes the size and ASCII measurement, cutting at the first # and then at the first ? of what remains yields the same reference as the bare URL, and rendering an admitted reference back as https://bsky.app/profile/<subject> and parsing it again yields that same reference.
```

RoundTrip

Domain

claim\-domain\:\:identity\_link\:\:bluesky\_profile\_ref

###### Treatment

Broad

###### Generator

```text
scheme in {http, https, HTTPS} x host in {bsky.app, www.bsky.app, BSKY.APP} x segment in {a DID, a handle in mixed case, a custom-domain handle} x trailing slash in {absent, present} x suffix in {empty, ?ref=share, ?a=1&b=2, #bio, ?ref=share#bio, #why?me, #a#b, ?} - every suffix ASCII and the whole candidate under 2048 bytes, so every case here is admitted
```

48 handle labels\, 864 cases

proptest default seed\, regressions persisted

###### Must include

```text
every admitted scheme and host spelling with and without the trailing slash
```

```text
a share query, a multi-pair query, a fragment, and a query followed by a fragment, each over both the handle and the DID form
```

```text
a fragment that itself contains a question mark, which must strip cleanly because the fragment is cut first
```

```text
a bare trailing question mark and a doubled hash
```

```text
a custom-domain handle such as alice.example.com
```

one URL

```text
proptest shrinking on the segment bytes and the suffix
```

```text
the parsed reference is compared with the one built from the lowercased host-free segment taken before any suffix was appended, by a reference constructor, not by re-running the parser on itself
```

```text
https://bsky.app/profile/alice.bsky.social?ref=share parses to a different reference from the bare URL, or .../profile/alice.bsky.social#why?me does, which is what cutting the query before the fragment would cause
```

###### Evidence

None.

###### L3

```text
Admission is exact, and in order: a candidate over 2048 bytes or holding any non-ASCII byte anywhere - query and fragment included - is refused before stripping; of what the strip leaves, a URL whose host is not bsky.app or www.bsky.app, whose path is not exactly /profile/<one non-empty segment>, or that carries userinfo, a port or any percent-encoding, is no profile reference at all. An ASCII query or fragment within the size cap never refuses: it is stripped.
```

Invariant

Domain

claim\-domain\:\:identity\_link\:\:bluesky\_profile\_ref

###### Treatment

Broad

###### Generator

```text
host in {bsky.app, www.bsky.app, bsky.app.evil.example, evil.example/bsky.app, bsky-app.com} x path in {/profile/x, /profile/x/y, /profile/, /profile, /PROFILE/x, /profile/..%2fx} x userinfo in {absent, user@} x port in {absent, :8443} x suffix in {empty, ?a=1, #f, ?a=1#f, #why?me, a query of 1 to 2100 ASCII bytes, a query holding a non-ASCII byte, a fragment holding a non-ASCII byte}
```

2100\-byte queries\, 2400 cases

proptest default seed\, regressions persisted

###### Must include

```text
bsky.app.evil.example; a two-segment path; an empty segment; a percent-encoded traversal segment; userinfo; an explicit port
```

```text
an otherwise valid URL whose length exceeds 2048 bytes SOLELY because of its query, which must be REFUSED because the cap is measured before stripping
```

```text
an otherwise valid URL whose query holds a non-ASCII byte, and one whose fragment does, both REFUSED because the ASCII check is measured before stripping
```

```text
an admitted URL carrying an ASCII query, an ASCII fragment, and both, which must be ADMITTED rather than refused
```

one URL

```text
proptest shrinking on the host, path and suffix strings
```

```text
admission is predicted by a reference predicate that measures the generated candidate whole, then drops the suffix, then checks the retained parts - independent of the parser
```

```text
a 2100-byte-query URL or a non-ASCII-query URL yields a reference, or https://bsky.app/profile/alice.bsky.social?ref=share yields none, or https://bsky.app.evil.example/profile/did:plc:abc yields one
```

###### Evidence

None.

###### L4

```text
The DID form never matches by prefix, extension or letter case: a DID-form link verifies only a byte-equal signer DID.
```

Invariant

Domain

claim\-domain\:\:identity\_link\:\:bluesky\_profile\_ref

###### Treatment

Broad

###### Generator

```text
signer DID matching did:[a-z]{1,8}:[A-Za-z0-9]{2,24} x link segment in {the DID, the DID plus 1 to 8 characters, the DID minus its last character, the DID uppercased}
```

256 cases

proptest default seed\, regressions persisted

###### Must include

```text
did:plc:abc against did:plc:abcd; did:plc:abc against did:plc:ABC
```

one link

```text
proptest shrinking on the DID and the extension
```

```text
equality is predicted by byte comparison of the two generated strings, never by the production comparison
```

```text
a link naming did:plc:abcd verifies the signer did:plc:abc
```

###### Evidence

None.

###### L5

```text
At most one extra GitHub request per proof check, and none at all when the bio already proved the DID.
```

Invariant

Application

cli\:\:verbs\:\:identity\_verify\:\:recheck\_and\_record and review\-app routes\:\:review\:\:permit\_for

###### Treatment

Broad

###### Generator

```text
the same worlds as the first law, driven through the real CLI binary against the loopback GitHub fake, whose recorded request paths are the observation
```

32 worlds

proptest default seed in the acceptance test\, regressions persisted

###### Must include

```text
a world where the bio proves it; a world where the bio holds another DID; a world where the account has no bio
```

one verify invocation over one link

```text
proptest shrinking on the world description
```

```text
the fake HTTP boundary request-path list is counted, not any production counter
```

```text
a check whose bio named the signer still requests /users/{login}/social_accounts
```

###### Evidence

docs\/architecture\/models\/github\_social\_accounts\_proof\.qnt

###### L6

```text
At most BLUESKY_LINK_LIMIT handle resolutions per proof check, and none when the bio or a DID-form link already proved the DID.
```

Invariant

Application

claim\-domain\:\:identity\_link\:\:check\_link\_with\_social

###### Treatment

Broad

###### Generator

```text
0 to 8 bsky handle-form links, optionally preceded by a DID-form link naming the signer, with resolver answers in {the signer DID, another DID, no account}
```

8 links\, 256 cases

proptest default seed\, regressions persisted

###### Must include

```text
eight non-matching handle links; a DID-form link naming the signer followed by handle links
```

one check

```text
proptest shrinking on the link list
```

```text
the test resolver closure counts its own calls
```

```text
a profile with eight non-matching handle links causes more than four resolutions
```

###### Evidence

docs\/architecture\/models\/github\_social\_accounts\_proof\.qnt

###### L7

```text
Fail closed: any unreadable source records no check and mints no permit, while a resolver answering no account is a decision, not an outage.
```

Invariant

Adapter

claim\-domain\:\:identity\_link\:\:check\_link\_with\_social

###### Treatment

Broad

###### Generator

```text
failure injected at each point: the account read, the social-accounts read, each resolution; each as rate limit, 5xx, transport error, shape error and resolver unavailable; plus the resolver answering no account
```

64 cases

proptest default seed\, regressions persisted

###### Must include

```text
a resolver unavailable midway after two successful resolutions; a 403 on the social-accounts read; a resolver answering no account
```

one check

```text
proptest shrinking on the failure point
```

```text
the store check count before and after, read through the check read port, and the permit being absent
```

```text
a resolver outage records any verdict, or a no-account answer records nothing
```

###### Evidence

docs\/architecture\/models\/github\_social\_accounts\_proof\.qnt

###### L8

```text
The refusal names what was found, by this precedence over the closed outcome set: a link naming another DID, else a handle that resolves to no account, else no Bluesky link at all.
```

Invariant

Domain

claim\-domain\:\:identity\_link\:\:check\_link\_with\_social

###### Treatment

Finite

###### Cases

```text
no bsky link at all yields link_absent
```

```text
one DID-form link naming another DID yields link_different_did
```

```text
one handle link resolving to another DID yields link_different_did
```

```text
one handle link resolving to no account yields handle_unresolved
```

```text
one link naming another DID and one unresolvable handle yields link_different_did
```

```text
two unresolvable handles yield handle_unresolved
```

```text
the account is gone yields account_not_found, unchanged
```

```text
The outcome set is closed and tiny: the precedence is decided by two booleans (a different DID was named, a handle resolved to no account), so every distinct case is enumerated and a generator would add no reach.
```

###### Evidence

None.

###### L9

```text
Every recorded verdict round-trips through its stored token, and every retired token still decodes to its verdict.
```

RoundTrip

Infrastructure

claim\-domain\:\:identity\_link\:\:CheckVerdict

###### Treatment

Finite

###### Cases

```text
each of verified, did_missing, different_did, no_bio, account_not_found, link_absent, link_different_did and handle_unresolved decodes back to itself
```

```text
identity_changed decodes to nothing, as today
```

```text
CheckVerdict::ALL is a closed eight-member set; the existing test loops over every member exhaustively, which is stronger than any sample.
```

###### Evidence

None.

###### L10

```text
The review-app owner tier mints a permit exactly when the fresh repo owner is a listed user account and that owner bio or social accounts, read in the same request, name the signer DID.
```

Refinement

Application

claim\-domain\:\:authority\:\:may\_sign

###### Treatment

Broad

###### Generator

```text
repo reads in {found user-owned listed, found user-owned unlisted, found org-owned, renamed, gone, unfinished} x owner proof reads in {bio names the signer, bio names another, no bio, social accounts name the signer, social accounts name another, both name the signer, unfinished}
```

42 cases exhaustively

proptest default seed\, regressions persisted

###### Must include

```text
a bio naming another DID while the social accounts name the signer
```

```text
both sources unfinished
```

one publish request

```text
proptest shrinking on the two read descriptions
```

```text
the permit presence is predicted by a reference conjunction over the generated reads, and the number of create_claim_record calls is counted at the executor
```

```text
a permit is minted when the owner is unlisted, or refused when the social accounts name the signer
```

###### Evidence

None.

###### L11

```text
A pre-v10 check row reads with no proof source and its verdict unchanged, and renders without a source phrase.
```

Invariant

Infrastructure

adapter\-duckdb\:\:identity\_link\_checks

###### Treatment

Finite

###### Cases

```text
a row inserted before v10 with verdict verified reads back as verified with no source
```

```text
a v10 row with source social_accounts reads back with that source
```

```text
a row whose token is unknown refuses the read loudly, naming the token
```

```text
a store whose recorded version exceeds supported_version is refused at open with StorageSchemaMismatch, before any identity read
```

```text
Four distinct stored shapes exist (a pre-v10 row, a v10 row with a source, a row with an unknown token at the same version, and a store whose version exceeds the binary); they are enumerated against the real store in the adapter probe test.
```

###### Evidence

None.

###### L12

```text
The proof source is display-only and complete: Associated carries Some(source) exactly when the deciding check recorded one and None for a pre-v10 row, while every authority and contest decision IGNORES it - which DID is associated, when an account reads Contested, and what may_sign and may_sign_from_checks permit are identical whatever the source says or whether it is absent.
```

Invariant

Domain

claim\-domain\:\:identity\_link\:\:link\_view

###### Treatment

Broad

###### Generator

```text
link records over two DIDs and two account ids x deciding checks in {verified with source bio, verified with source social_accounts, verified with NO source (a pre-v10 row), link_absent, link_different_did, handle_unresolved, no_bio, account_not_found} x 0 to 3 checks per link in any order, including two DIDs verified for one account
```

12 records\, 512 cases

proptest default seed\, regressions persisted

###### Must include

```text
a verified pre-v10 row with no source, which must read Associated with None rather than refuse or default to bio
```

```text
two DIDs verified for one account, one with each source and one with none, which must all read Contested with no source influence
```

```text
the same world run twice with the sources swapped, which must give identical standings apart from the printed source
```

one link\_view call\, one may\_sign call

```text
proptest shrinking on the record and check lists
```

```text
the standing and the permit are computed for the generated world and again for the same world with every source erased to None; the two must agree on everything except the source field itself
```

```text
erasing or swapping the sources changes any standing, any Contested verdict or any permit; or a pre-v10 verified row reads as anything other than Associated with None
```

###### Evidence

None.

###### L13

```text
The publish gate and the CLI agree on every world: for the same fresh reads and the same resolver answers, may_sign permits exactly when the CLI two-source check would verify - handle-form links included - and an unresolvable or unanswered planned handle yields Unfinished, never ProofNoLongerHolds.
```

Refinement

Application

claim\-domain\:\:authority\:\:may\_sign

###### Treatment

Broad

###### Generator

```text
bio in {names the signer, names another, no DID, absent} x social accounts: 0 to 5 entries over {DID form naming the signer, DID form naming another, handle form, a non-bsky URL} x per-handle answers in {the signer DID, another DID, no account, unavailable, NO ANSWER SUPPLIED} x repo reads in {found user-owned listed, org-owned, renamed, gone, unfinished}
```

5 entries\, 1024 cases

proptest default seed\, regressions persisted

###### Must include

```text
a handle-form-only world that resolves to the signer, which must PERMIT at publish and verify in the CLI - the exact divergence this law exists to forbid
```

```text
a planned handle with no answer supplied, which must yield Unfinished and must NOT mark the account unverified
```

```text
a resolver outage after one successful non-matching resolution
```

```text
a world where the bio proves, which must spend zero resolutions at publish
```

one publish request\, one CLI check

```text
proptest shrinking on the entry list and the answer list
```

```text
the permit decision is compared against the CLI check_link_with_social outcome over the same generated world, and the count of create_claim_record calls and of mark_account_unverified calls is observed at the executor
```

```text
a handle-form-only proof that verifies in the CLI is refused at publish, or an unanswered planned handle marks the account unverified
```

###### Evidence

None.

##### Refuted

```text
The social-accounts link is canonical, so a link resolving to another DID disproves a bio that names the signer.
```

```text
Law scope, not a carrier defect: both fields are owner-only editable, so both are owner assertions, and ADR-076 section 4 already admits several DIDs for one account with only the signed-in one counting. Making one field override the other invents a precedence the authority does not have.
```

```text
A user migrating adds https://bsky.app/profile/new.handle for a new DID while the bio still holds the old DID. Under the canonical rule neither DID verifies: the new one is refused by the stale bio under a bio-canonical reading and the old one by the new link under a link-canonical reading, breaking promise P2 exactly during the migration the fallback exists for.
```

```text
A ghost witness recording that the check verified is enough to prove the verdict had evidence.
```

```text
Observation defect: a witness assigned inside the verifying branch observes the decision, not the evidence, so the invariant is vacuous. The witness must be a function of the observation alone (the bio state, the link form, the resolver answer).
```

```text
In the Quint model the mutant that treats a handle resolving to ANOTHER DID as a proof left proofRequiresEvidence green while the witness was set in the verifying branch; with the witness derived from the resolver answer alone, the same mutant is refuted immediately.
```

```text
GitHub provider field identifies a Bluesky link, so the check can select entries whose provider is bluesky.
```

```text
Boundary defect: the provider slug is a designation GitHub assigns, and it stores a link it does not recognize as generic. Deciding on the slug would be blind exactly where it diverges from the URL.
```

```text
A user whose bsky.app profile link is stored with provider generic would never be read, so a correct proof would be refused as link_absent.
```

```text
A one-way handle resolution (resolveHandle alone) is enough to turn a handle into a proven DID.
```

```text
Boundary defect: a handle resolution alone proves only what the resolver says now. confirmed_identity requires three further facts - the document names its own DID, it lists at://<handle>, and it declares an #atproto_pds service - before the binding is the account holder own statement.
```

```text
A handle whose resolver record points at a DID whose document does not claim that handle, or whose document names another id or declares no #atproto_pds service, would grant a GitHub proof to a DID the handle owner never bound; resolve_identity refuses all three as NotFound, a one-way resolve_handle would refuse none of them.
```

##### Claims

###### C1

```text
A ProvenLink cannot exist unless a source read on this very check named the author DID.
```

```text
A DID would gain signing authority over a GitHub identity and its owned repos that it does not control, and the link would publish as an owner assertion to every federated reader.
```

claim\-domain\:\:identity\_link

```text
a GithubObservation naming an account, a SocialRead, and the resolver answers for at most four handles
```

check\_link\_with\_social

LinkDraft\:\:new and claim\_domain\:\:authority\:\:may\_sign

```text
the published sameAs record on the PDS and the verified line of openlore identity list
```

```text
SocialAccount and GithubAccountProfile are plain port values Rust cannot confine to one crate, so a caller could fabricate them; held by the existing authority_evidence_only_from_adapters rule plus the behavioural property, exactly the honest limit ADR-089 section 6 already records
```

###### C2

```text
An unreadable source cannot produce a recorded check or a permit.
```

```text
A transient GitHub or resolver outage would silently disprove a real link, strip signing authority and hide a users claims.
```

claim\-domain\:\:identity\_link

```text
the GithubRead, SocialRead and HandleResolution answers, each with its unreadable arm
```

RecheckUnreadable \(the error arm carries no LinkCheck\, so there is nothing to record\)

cli\:\:verbs\:\:identity\_verify\:\:recheck\_and\_record and the review\-app routes

```text
the GitHub could not be read line, exit status 0 with no new check, and the unchanged identity list standing
```

```text
a caller that maps the error arm onto a verdict itself; held by the arch rule confining proof rules to the pure core and by the fail-closed property over injected failures
```

###### C3

```text
A URL that is not exactly a bsky.app profile URL cannot become a BlueskyProfileRef.
```

```text
A look-alike host such as bsky.app.evil.example, or a traversal or multi-segment path, would carry a proof, and an attacker-controlled page would decide a GitHub identity.
```

claim\-domain\:\:identity\_link

```text
any UTF-8 string of at most 2048 bytes from the social-accounts url field
```

bluesky\_profile\_ref

bluesky\_links\_of and check\_link\_with\_social

```text
the refusal line naming link_absent, and the absence of any resolver request at the fake HTTP boundary
```

```text
none through serde: the variants hold private fields, there is no public raw constructor and no Deserialize; a Clone of an admitted value is still admitted
```

##### States

Admitted

```text
the bio names the signer DID as an exact token: verified, source bio, no extra request
```

None.

Admitted

```text
the bio names no DID and a DID-form bsky link names the signer: verified, source social_accounts, one extra GitHub request, no resolution
```

None.

Admitted

```text
the bio names no DID and a handle-form bsky link resolves to the signer: verified, source social_accounts, one extra GitHub request and one resolution
```

None.

Admitted

```text
several bsky links of which one names the signer: verified, at most four resolutions, first match wins
```

None.

Admitted

```text
the bio names DID X and a link resolves to DID Y: both are owner assertions; each DID verifies for its own reader and the account reads Contested under the unchanged ADR-085 rule
```

None.

Admitted

```text
no source proves it: one recorded refusal naming link_different_did, handle_unresolved or link_absent; the published link is never retracted
```

None.

Admitted

```text
any source unreadable: nothing recorded, no permit, state unchanged, the reason shown
```

None.

Admitted

```text
a pre-v10 check row: readable, verdict unchanged, no proof source
```

None.

Excluded

```text
Verified with no source naming the signer DID on that check
```

None.

Excluded

```text
a recorded verdict after an unreadable source
```

None.

Excluded

```text
more than one extra GitHub request or more than four resolutions per check
```

None.

Excluded

```text
a proof from any host other than bsky.app or www.bsky.app, or from a path other than /profile/<one segment>
```

None.

Excluded

```text
a DID matched by prefix, extension or letter case
```

None.

Excluded

```text
a handle accepted from a one-way resolution the DID document does not confirm
```

None.

Excluded

```text
a check recorded by scrape github from a profile alone that DISPROVES a link (the second source was not read)
```

None.

Unknown

```text
whether GitHub ever serves a Bluesky social account URL in a form outside the admitted set (http, a trailing slash, a www host, percent-encoding) often enough to lock users out
```

DELIVER\: the required CI contract test over the recorded users\_social\_accounts\.json fixture\, plus the optional scheduled live smoke

Unknown

```text
whether GET /users/{login}/social_accounts answers for an account whose profile read 404s, and under which status
```

DELIVER\: the adapter reshape fails closed either way\, so the open question is only the message a user sees

Unknown

```text
whether the public handle resolver needs its own rate budget once many federated readers re-check the same links
```

platform\/DEVOPS\: revisit when re\-check volume is observed\; the per\-check cap of four bounds one check\, not the aggregate

Unknown

```text
how many existing users prove by bio today, so how long the fallback must stay
```

product owner\: the retirement of the bio fallback is a later Request by scope

##### Models

Quint

docs\/architecture\/models\/github\_social\_accounts\_proof\.qnt

###### Properties

proofRequiresEvidence

Invariant

```text
A verified verdict always carries a witness that a source named the signer DID on this check, and that witness is a function of the observation alone.
```

claim\_domain\:\:identity\_link\:\:check\_link\_with\_social

crates\/claim\-domain\/src\/identity\_link\.rs\:254

failClosedRecordsNothing

Invariant

```text
An unreadable source leaves the verdict undecided and records nothing.
```

claim\_domain\:\:identity\_link\:\:RecheckUnreadable

crates\/claim\-domain\/src\/identity\_link\.rs\:892

githubBudget

Invariant

```text
At most one extra GitHub read per check, and none when the bio proved the DID.
```

ports\:\:GithubPort\:\:read\_social\_accounts

crates\/ports\/src\/lib\.rs\:583

resolutionBudget

Invariant

```text
At most BLUESKY_LINK_LIMIT handle resolutions per check, and none when the bio or a DID-form link proved the DID.
```

claim\_domain\:\:identity\_link\:\:BLUESKY\_LINK\_LIMIT

crates\/claim\-domain\/src\/identity\_link\.rs\:104

recordedIffDecided

Invariant

```text
A check is recorded exactly when it decided a verdict.
```

ports\:\:IdentityLinkCheckWritePort\:\:record\_check

crates\/ports\/src\/identity\_link\_check\.rs\:30

###### Atoms

State

bio

claim\_domain\:\:identity\_link\:\:bio\_verdict

crates\/claim\-domain\/src\/identity\_link\.rs\:88

None.

State

didFormNamesSigner

claim\_domain\:\:identity\_link\:\:BlueskyProfileRef\:\:Did

crates\/claim\-domain\/src\/identity\_link\.rs\:102

None.

State

handleLinks

claim\_domain\:\:identity\_link\:\:BlueskyProfileRef\:\:Handle

crates\/claim\-domain\/src\/identity\_link\.rs\:102

None.

State

verdict

claim\_domain\:\:identity\_link\:\:CheckVerdict

crates\/claim\-domain\/src\/identity\_link\.rs\:109

None.

State

source

claim\_domain\:\:identity\_link\:\:ProofSource

crates\/claim\-domain\/src\/identity\_link\.rs\:107

None.

State

recorded

ports\:\:IdentityLinkCheckWritePort\:\:record\_check

crates\/ports\/src\/identity\_link\_check\.rs\:30

None.

State

unreadable

claim\_domain\:\:identity\_link\:\:RecheckUnreadable

crates\/claim\-domain\/src\/identity\_link\.rs\:892

None.

Action

readAccount

ports\:\:GithubPort\:\:read\_account

crates\/ports\/src\/lib\.rs\:583

```text
one HTTP GET; its body is the only bio the check sees
```

Action

readSocialAccounts

ports\:\:GithubPort\:\:read\_social\_accounts

crates\/ports\/src\/lib\.rs\:583

```text
one HTTP GET under the login the account read served; a rename between the two reads is the named residual race
```

Action

resolveOneHandle

ports\:\:IdentityLookupPort\:\:resolve\_identity

crates\/ports\/src\/identity\_resolve\.rs\:101

```text
one resolveHandle call plus one DID-document read, both inside the port; the pair is atomic to the check
```

Action

refuse

claim\_domain\:\:identity\_link\:\:ProofCheck\:\:Disproved

crates\/claim\-domain\/src\/identity\_link\.rs\:213

None.

Constant

LINK\_LIMIT

claim\_domain\:\:identity\_link\:\:BLUESKY\_LINK\_LIMIT

crates\/claim\-domain\/src\/identity\_link\.rs\:104

None.

State

sawSignerNamed

model\-only\: the ghost witness of what the sources said\, with no runtime symbol

model\-only

None.

State

sawOtherNamed

model\-only\: the ghost witness behind the refusal precedence\, with no runtime symbol

model\-only

None.

State

sawHandleGone

model\-only\: the ghost witness behind the refusal precedence\, with no runtime symbol

model\-only

None.

###### Assumptions

```text
One proof check at a time: no second reader and no concurrent writer, because a check is a read-decide-append inside one CLI invocation or one HTTP request and the store row is insert-only.
```

```text
Which URL string parses to which link form is abstracted into the world description; the parser own laws are checked by property tests, not by this model.
```

```text
account_not_found and the ADR-085 login-then-id rename resolution are abstracted away: they are unchanged by this design.
```

```text
The state space is bounded at 12 steps; the protocol terminates in at most 8, so the bound covers every behaviour plus stuttering.
```

###### Mutants

######## N1

```text
A handle resolving to ANOTHER DID is treated as a proof (the signer test in resolveOneHandle is widened).
```

###### Kills

proofRequiresEvidence

######## N2

```text
A failed social-accounts read records link_absent instead of nothing.
```

###### Kills

failClosedRecordsNothing

######## N3

```text
A bio that proved the DID no longer short-circuits the social-accounts read.
```

###### Kills

githubBudget

######## N4

```text
The four-link cap is removed and every handle link is resolved.
```

###### Kills

resolutionBudget

######## N5

```text
A decided refusal is not recorded.
```

###### Kills

recordedIffDecided

##### Closure

```text
the two-source GitHub-DID proof verdict
```

Safety

Pass

DesignedNotBuilt

```text
Quint 0.33.1, Apalache backend through quint verify, bound 12 steps: proofRequiresEvidence, failClosedRecordsNothing, githubBudget, resolutionBudget and recordedIffDecided each verified with no violation, and each refuted by its own mutant. Runtime is unbuilt: no production code exists yet.
```

###### Evidence

docs\/architecture\/models\/github\_social\_accounts\_proof\.qnt

```text
a verified link proved only by the social-accounts source, with no DID in the bio (P1)
```

Inhabitation

Pass

DesignedNotBuilt

```text
quint run found a trace reaching verdict verified with source social_accounts and a bio naming no DID (the counterexample to noBioVerificationIsImpossible); the bio fallback at zero extra cost (P2) and the link_different_did refusal (P3) have their own found traces.
```

###### Evidence

docs\/architecture\/models\/github\_social\_accounts\_proof\.qnt

```text
the proof, and the proof source, reaching a public driving port
```

PublicReachability

Pass

DesignedNotBuilt

```text
Verdict chain: the public GET /users/{login} and GET /users/{login}/social_accounts bodies plus resolve_identity answers reach bluesky_profile_ref and check_link_with_social (crates/claim-domain/src/identity_link.rs:254, extended), whose ProvenLink reaches LinkDraft::new (:295, existing) and the record_check port (crates/ports/src/identity_link_check.rs:30, migrated), observed at the openlore identity link and openlore identity verify stdout and at the published sameAs record on the PDS. Source chain, for E14: the recorded proof_source column (crates/adapter-duckdb/src/identity_link_checks.rs:104, migration v10) is selected by LATEST_CHECKS_SQL (:33) and decoded (:119) into LinkCheck (crates/ports/src/identity_link_check.rs:30), carried over IdentityLinkCheckReadPort::latest_checks into LatestCheck (crates/claim-domain/src/identity_link.rs:445) and by link_view (:571) into LinkStanding::Associated (:459), printed by the CLI renderer (crates/cli/src/render/identity.rs:85) and the viewer renderer (crates/viewer-domain/src/linked_identity.rs:152). Both chains are acyclic, every site is named, and none is built yet.
```

###### Evidence

None.

```text
progress of one proof check
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: the whole check is one bounded synchronous request-response sequence inside one CLI invocation or one HTTP request, with at most one extra GitHub read and at most four resolutions, each under the existing 10-second lookup timeout and the adapter request timeout; there is no queue, no retry loop, no background step and no second actor to schedule, so no step waits on another process scheduling.
```

###### Evidence

None.

```text
the bsky.app profile URL admission rules, including the pre-strip size and ASCII measurement and the ordered strip
```

Safety

Blocked

DesignedNotBuilt

```text
The model abstracts the parser into its world description, so no checker has decided which strings are admitted, nor that measuring the candidate as given and then stripping at the first # and the first ? is canonical and total. The claim rests on the three Broad property laws (the ordered canonical round trip, exact admission including the pre-strip refusals, and no prefix or letter-case match of a DID) and stays BLOCKED under the recorded human waiver of 2026-11-30; a reviewer must not read it as checked.
```

###### Evidence

None.

##### Risks

###### Y1

Stressor

```text
Negates "GitHub serves GET /users/{login}/social_accounts": the endpoint 404s, is renamed, or stops serving anonymously.
```

```text
Every bio-proved link keeps verifying with no extra request; published links are never retracted.
```

```text
Every social-accounts proof degrades to unreadable, so no check is recorded and no permit is minted for those accounts.
```

```text
Recording a refusal that strips signing authority because an endpoint disappeared.
```

```text
The bio fallback is the surviving proof path, which is exactly why retiring it stays a later Request; a required CI contract test over the recorded fixture and an optional live smoke are the early warning.
```

DELIVER \(contract test\) and platform \(live smoke\)

###### Y2

Stressor

```text
Negates "the configured handle resolver and PLC directory are reachable": a resolver or directory outage.
```

```text
Bio proofs and DID-form link proofs verify with no resolver dependency at all.
```

```text
Handle-form checks record nothing and refuse signing with the reason named.
```

```text
A recorded verdict or a minted permit while a needed resolution is unavailable.
```

```text
A user whose only proof is a handle-form link cannot publish during an outage; the remediation the message must offer is the DID form of the same link, which needs no resolver.
```

product\/UX wording\, carried into the acceptance oracle

###### Y3

Stressor

```text
Negates "the login does not change between the account read and the social-accounts read": a rename, and re-registration of the freed login, lands between the two consecutive requests.
```

```text
login_seen is always the login from the profile body, and the account number on the link comes from that same body, never from the social-accounts response.
```

```text
The social-accounts read may answer for the account that now holds that login, because the endpoint carries no account identity to confirm against.
```

```text
Nothing new is forbidden that the bio path did not already allow: the bio of a re-registered login has the same exposure and ADR-085 resolves it on the next check.
```

```text
A sub-second window in which a verified social-accounts proof could read a stranger links. Accepted, same class as the roughly 60 second staleness of ADR-076 section 6. The remedy, deferred because no incident names it: one confirming GET /user/{id} on the social-verified path only, at plus one request.
```

architect\: revisit if GitHub adds an id\-keyed social\-accounts endpoint or an incident appears

###### Y4

Stressor

```text
Negates "a profile carries at most a handful of social accounts": a crafted or crowded profile carries many bsky.app links.
```

```text
At most four links are looked at and at most four resolutions happen, so one check can never be amplified into many resolver requests for every federated reader.
```

```text
A link beyond the first four is ignored, so a user who buried their proof at position five is refused link_absent.
```

```text
An unbounded number of resolver requests per check.
```

```text
The refusal message must say that only the first four Bluesky links are read, otherwise the user cannot act on it.
```

DELIVER wording\, observed by the acceptance oracle

###### Y5

Stressor

```text
Negates "only the account owner edits the GitHub profile": the GitHub account is compromised.
```

```text
The DID side is still proven by the signature or the self-attested provenance, so an attacker can only link their own DID.
```

```text
The attacker links their DID to the account they control, exactly as they could through the bio today.
```

```text
Nothing new: the exposure is unchanged by this design.
```

```text
Unchanged ADR-076 residual risk; the next check after recovery shows the truth and the account reads Contested while both proofs stand.
```

accepted\, no new obligation

###### Y6

Stressor

```text
Negates "the binary and its local store are the same version": an older openlore opens a v10 store, or a sibling build at the same version wrote an unknown verdict token.
```

```text
Neither case can misread a verdict. probe_schema_version refuses the newer store at open with StorageSchemaMismatch, naming the observed and supported versions; within one version decode_check refuses an unrecognised token loudly, naming it.
```

```text
The older binary cannot open the store at all, so every verb fails at startup rather than only the identity read; the same-version token case fails the identity read.
```

```text
A silently wrong verdict, and an unknown token read as not-verified.
```

```text
No downgrade path exists and none is designed; the store is local and single-binary. The two mechanisms are distinct and the contract test exercises both.
```

DEVOPS\/release notes

###### Y7

Stressor

```text
Second independent stressor set, walked over the finished design: a signer whose DID is did:web:example.com puts the DID form in the link.
```

```text
is_did_shaped admits any lowercase method, and the comparison is byte equality, so a did:web signer verifies with no resolution at all.
```

```text
Nothing degrades.
```

```text
Nothing.
```

```text
Finding: no change needed; the admitted-state list now names it explicitly so a reviewer does not read did:plc as a restriction.
```

none

###### Y8

Stressor

```text
Second independent stressor set: a user puts the bsky.app link in the GitHub website/blog field instead of social accounts.
```

```text
The verdict is link_absent, which is accurate: no social account holds the link.
```

```text
The user is refused although a Bluesky link is visible on their profile page.
```

```text
Reading the blog field as a proof, which would widen the proof surface past the one field the decision names.
```

```text
Finding: the remediation must name the social-accounts field specifically, not "add a Bluesky link"; otherwise the user re-reads their own profile and disagrees with the message.
```

DELIVER wording\, observed by the acceptance oracle

###### Y9

Stressor

```text
Second independent stressor set: GitHub serves a social-accounts entry whose url is null or whose body is an object rather than an array.
```

```text
The strict reshape makes it ApiShape, which is GitHub unavailable, so nothing is recorded.
```

```text
The whole check is unreadable, even though other entries might have been fine.
```

```text
Skipping the malformed entry silently and refusing on the rest, which would turn a contract drift into a user-facing refusal.
```

```text
Finding: the contract test must carry a null-url and a non-array case; recorded as a contract-test case.
```

DELIVER contract test

###### Y10

SinglePointOfFailure

```text
The one server-side public-read GitHub PAT (ADR-076 section 1) now serves up to two requests per proof check instead of one.
```

```text
The per-DID and global limits of ADR-076 section 2 still bound one user share, and the floor of 300 remaining still pauses a scan.
```

```text
The number of checks per hour falls by up to half when bios stop proving, which is the intended migration direction.
```

```text
Exhausting the shared budget silently: the rate budget is read and reported through the existing AuthReport channel.
```

```text
The budget arithmetic is restated in the ADR; a sustained shortfall is the existing ADR-076 revisit trigger toward per-user OAuth.
```

DEVOPS tunes the configured limits

###### Y11

SinglePointOfFailure

```text
The single configured handle resolver and PLC directory are a new dependency of handle-form proofs, in both the CLI and the review app.
```

```text
The DID form of a link, and the bio, need neither of them, so a proof path that survives the outage always exists.
```

```text
Handle-form checks are unreadable while either host is down.
```

```text
Contacting a resolver on a private, loopback or link-local address: every constructor stays SSRF-guarded (U-49).
```

```text
No second resolver is configured; the obligation is to tell the user the DID form needs no resolver.
```

platform\/DEVOPS

###### Y12

Bypass

```text
SocialAccount is a plain port value with no construction confinement: any crate could fabricate one, exactly as ADR-089 section 6 already records for RepoFacts and GithubAccountProfile.
```

```text
The permit and the ProvenLink still cannot be built except through the pure gate.
```

```text
A lint gap would let a caller feed the gate a value it did not read.
```

```text
Freshness resting on nothing: it rests on the arch rule plus the behavioural property over every request path.
```

```text
The honest limit of ADR-089 section 6 extends to the new value; the authority_evidence_only_from_adapters allowlist must name it.
```

DELIVER\: extend the arch rule allowlist

###### Y13

Bypass

```text
A caller could map the unreadable arm of a read onto a verdict itself, bypassing the fail-closed rule, or parse a bsky.app URL outside the pure core.
```

```text
The new arch rule confines the bsky.app host and /profile/ path literals to claim-domain and test support.
```

```text
Nothing while the rule holds.
```

```text
A proof-admission rule living in an adapter, a route or a verb.
```

```text
The rule is the enforcement; it is listed as an architectural test with its own oracle and command.
```

DELIVER

###### Y14

Bypass

```text
Process failure part way through a check (crash between the social read and the insert).
```

```text
Nothing is half-applied: a check is one insert at the end of the decision, and the table is insert-only.
```

```text
The check is simply not recorded; the next run repeats it.
```

```text
A partially recorded or updated check row.
```

```text
None beyond the existing insert-only design; a re-run converges because the decision is a pure function of fresh reads.
```

none

##### Architectural tests

###### T1

```text
Every Bluesky-proof admission rule lives in the pure core: the bsky.app host literal and the /profile/ path literal appear only in crates/claim-domain/src/identity_link.rs and under crates/test-support, never in an adapter, a route or a verb. The rule scans every production source under crates/*/src, so a member added later is covered, and it reports each violating path.
```

xtask\/tests\/github\_social\_accounts\_architecture\.rs

```text
cargo test -p xtask --test github_social_accounts_architecture
```

###### T2

```text
The offline readers hold no new capability: the identity list module names no IdentityLookupPort and no GithubPort, extending the existing identity_link_readers_hold_no_write_handle rule, and the indexer reaches neither GithubPort nor any proof rule, directly or transitively.
```

xtask\/tests\/github\_social\_accounts\_architecture\.rs

```text
cargo test -p xtask --test github_social_accounts_architecture
```

###### T3

```text
The authority-evidence allowlist covers the new port value: SocialAccount is constructed only in adapter-github, adapter-duckdb and test support, so what the signing gate decides from is never built by the code that consumes it (the ADR-089 section 6 rule, extended to the new value).
```

xtask\/tests\/review\_app\_architecture\.rs

```text
cargo test -p xtask --test review_app_architecture
```

##### Contract tests

###### T4

```text
GitHub and the adapter can change apart, so the social-accounts response shape is pinned against a recorded fixture: the real adapter reshape decodes it, and a bsky.app entry becomes a profile reference whatever its provider slug.
```

GET \/users\/\{login\}\/social\_accounts\: an array of \{provider\, url\}

crates\/test\-support\/fixtures\/github\/users\_social\_accounts\.json

crates\/adapter\-github\/src\/lib\.rs\:404

```text
the recorded fixture decodes into the port values, an entry with provider bluesky and one with provider generic both yield a BlueskyProfileRef, a null url and a non-array body both yield ApiShape, and a list over 64 entries yields ApiShape
```

crates\/adapter\-github\/tests\/social\_accounts\_shape\.rs

```text
cargo test -p adapter-github --test social_accounts_shape
```

###### T5

```text
The stored check row outlives the binary version that wrote it, so the real store is driven on both failure mechanisms (the schema refusal at open for a newer store, and the loud unknown-token refusal within one version) and on the v10 rebuild that widens the v7 CHECK. AUTHORED BY CRAFT at the oracle path below, which the design declared but had assigned to no role; craft authored it with 8 passing expectations.
```

identity\_link\_checks row\: verdict token plus the new nullable proof\_source column \(migration v10\)

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:104

crates\/adapter\-duckdb\/src\/identity\_link\_checks\.rs\:119

```text
inserting each of the eight tokens and reading the latest back yields the same verdict and source; a row written without proof_source reads None; a row holding an unrecognised token makes the read fail with the token named; a store whose recorded version is raised above supported_version is refused at open with StorageSchemaMismatch naming both versions, before any identity read; and rows written before v10 survive the rebuild with their own check_id, so the latest-check tie-break still decides as it did
```

crates\/adapter\-duckdb\/tests\/identity\_link\_checks\_probe\.rs

```text
cargo test -p adapter-duckdb --test identity_link_checks_probe
```

## ADRs

- ADR\-002 GitHub\-DID proof from the profile social\-accounts Bluesky link\, resolved to the DID\, with the bio token as the migration fallback — Proposed
