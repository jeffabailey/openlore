# Acceptance brief: github\-proof\-social\-accounts

## Slices

### S1

##### Covers

P1

P4

```text
A GitHub profile whose bio names no DID lists one Bluesky profile link, and the person links their GitHub account and then re-checks it
```

```text
The link is published from their DID to their GitHub account with the public profile page and account number as evidence; the list of linked identities and the re-check each show a verified line naming the DID, the account by login and by numeric GitHub id, and the Bluesky link in the social accounts as what proved it; and the re-check reads only the public profile and the public social accounts and resolves the handle once
```

```text
I prove my GitHub account with the Bluesky link already on my profile, with no DID text in my bio, and I can see it verified and read which place proved it
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:my\_bluesky\_link\_in\_my\_social\_accounts\_proves\_my\_did\_with\_nothing\_in\_my\_bio

```text
A build that proved the DID from any Bluesky link found anywhere on the profile, rather than from the social accounts entry, would still pass the verdict assertions; the request-path assertion in the same test refuses it, because it pins the two endpoints read and the single handle resolution
```

###### Obligations





##### Covers

P2

```text
A GitHub profile whose bio names the DID is linked, both with nothing else listed and with other platforms plus a stranger's Bluesky link listed
```

```text
The link is published and shown as verified with the bio named as what proved it, and the social-accounts endpoint is never read and no Bluesky handle is resolved
```

```text
I proved my account the old way, with the DID in my bio, and nothing changes for me
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:the\_did\_in\_my\_bio\_still\_proves\_my\_account\_and\_my\_social\_accounts\_are\_not\_read\_at\_all

```text
A build that read the social accounts anyway and then preferred the bio would still show verified from the bio; the request assertions in the same test refuse it, because they pin the profile read as the only GitHub request and zero handle resolutions
```

###### Obligations




##### Covers

P1

P2

```text
A GitHub profile whose bio names a stranger's DID lists the person's own Bluesky profile link
```

```text
The link is published and shown as verified with the social accounts named as what proved it; nothing is refused and no conflict is reported
```

```text
While I am moving my proof from my bio to my Bluesky link, a stale DID in my bio never blocks me
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:my\_bluesky\_link\_proves\_my\_did\_even\_when\_my\_bio\_names\_another\_did

```text
A build that treated two sources naming different DIDs as a conflict could still publish if it resolved the conflict in favour of the link; the test refuses that by requiring the published record and the verified line for the signed-in DID with no refusal text
```

###### Obligations


##### Covers

P1

```text
The sixteen shapes of a Bluesky profile link a person copies from the app or a browser, each in turn as the only entry of the social accounts: by handle, by custom-domain handle, by DID, in capitals, over plain http, on the www host, with a trailing slash, with a share query, with two query pairs, with a fragment, with a query and then a fragment, with a fragment holding a question mark, with two hashes, and with a bare question mark
```

```text
Each shape proves the same DID: the re-check reports it verified with the social accounts named as what proved it
```

```text
Whatever shape of my Bluesky profile link I paste into GitHub, it counts as the same proof and I need not tidy it
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:every\_bluesky\_profile\_link\_i\_can\_paste\_proves\_the\_same\_did

```text
A build that admitted far too much, for example any URL whose host merely contains the Bluesky host, would still pass every shape here; the companion refusal test pins the look-alike host, the traversal segment, the oversize query and the non-ASCII byte, and the three parser laws at their own locator pin the whole admitted set. The custom-domain spelling is observed in its own world, because a DID document claims back one handle, so a second handle for the same DID could not be confirmed by it
```

###### Obligations









##### Covers

P3

```text
A GitHub profile whose bio names no DID, in turn with: other platforms only, a Bluesky link naming another DID, a handle resolving to another DID, a handle nobody holds, a stranger's DID beside an unheld handle, two unheld handles, a handle whose Bluesky account disowns it, a handle whose account declares no Bluesky server, and an account that no longer exists
```

```text
Each attempt is refused and names what was found - no Bluesky profile link, the link names someone else's DID, the handle resolves to no usable Bluesky account, or the account no longer exists - with nothing published and the proof history unchanged
```

```text
When nothing on my profile proves my DID I am told which of the places that were checked held what, instead of a bare failure
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:nothing\_is\_linked\_unless\_a\_source\_names\_my\_did\_and\_the\_refusal\_names\_what\_was\_found

```text
A build that collapsed the three link outcomes into one token would fail these rows, but a build that accepted a one-way handle resolution could still pass the first six; the disowning-document and no-server rows refuse it, because both must read as the handle not resolving to a usable account
```

###### Obligations











##### Covers

P3

```text
A published link whose bio no longer names the DID, and whose Bluesky link the person has since removed from their social accounts, is re-checked
```

```text
The re-check says there is no Bluesky profile link AND that the bio names no DID, so each place that was checked reports what it held; it names the social accounts section and that only the first four Bluesky links are read, offers the bio as the other way to pass, never asks the person to remove a query or a fragment from the link they pasted, leaves the published link published, and the reader shows the claim with its proof gone
```

```text
If my Bluesky link disappears I keep my published claim, I am told what each of the two places held, and I am told both ways to pass - where to put the link, and that my bio still works
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:when\_my\_bluesky\_link\_is\_gone\_my\_published\_link\_stays\_published\_and\_i\_am\_told\_where\_to\_put\_it\_back

```text
A refusal that named only the place that failed would pass the old assertion, which asked only for the social-accounts field; it now fails, because the bio was read too and must say what it held, and because both ways to pass must be offered. The way the bio route is offered is asserted as the fact, over any honest spelling, so a wording change cannot read as a failure. A build that also silently retracted the published record would still pass the wording, so the same test counts the published records before and after
```

###### Obligations



##### Covers

P3

```text
A published link whose only possible proof is its social accounts, carrying in turn a look-alike host, the real host inside another host's path, a hyphenated look-alike, a second path segment, an empty segment, a non-profile path, a percent-encoded traversal segment, user information, an explicit port, a path in capitals, a query that takes the whole link over 2048 bytes, a non-ASCII character in the query, and a non-ASCII character in the fragment
```

```text
Every one of them proves nothing: the re-check says there is no Bluesky profile link, and no Bluesky handle is resolved at all
```

```text
A link that only looks like a Bluesky profile link can never prove my identity, and an attacker's page is never contacted on my behalf
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:a\_url\_that\_is\_not\_exactly\_a\_bluesky\_profile\_link\_proves\_nothing\_and\_asks\_no\_resolver

```text
A build that refused everything, including the valid shapes, would pass this test; the admitted-shapes test refuses that. A build that measured the size and the ASCII rule after stripping the query would still pass twelve rows, so the oversize-query and non-ASCII rows are here as separate rows
```

###### Obligations






##### Covers

P3

```text
A Bluesky profile link naming a DID that resembles the signed-in one: one character longer, one character shorter, in capitals, and a longer DID the signed-in one is a prefix of
```

```text
Each is refused as a link naming someone else's DID, and no handle is resolved
```

```text
Nobody can borrow my verified identity with a DID that merely looks like mine
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:a\_bluesky\_link\_naming\_a\_did\_that\_merely\_resembles\_mine\_proves\_nothing

```text
A build comparing DIDs case-insensitively would still pass the longer, shorter and prefix rows; the capitals row refuses it
```

###### Obligations




##### Covers

P3

```text
A published link proved by a Bluesky handle, re-checked while the public handle resolver and DID directory cannot be reached, and again while the directory fails on the DID document
```

```text
Nothing is recorded: the message says Bluesky resolution could not be reached and nothing was recorded, offers the DID form of the link which needs no resolver, the re-check still ends successfully, and the reader shows the earlier verified standing unchanged
```

```text
A Bluesky outage never takes my verified identity away, and I am told the one thing I can do about it
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:while\_bluesky\_resolution\_cannot\_be\_reached\_nothing\_is\_recorded\_and\_i\_am\_offered\_the\_did\_form

```text
A build that recorded nothing but also said nothing would pass the store assertion; the message assertions refuse it. A build that treated an unheld handle as an outage would pass here, so the refusal table records the unheld handle as a decision
```

###### Obligations



##### Covers

P3

```text
A GitHub profile whose bio names no DID and whose social accounts endpoint in turn runs out of anonymous budget, is unavailable, answers nothing for the account, answers an object instead of a list, answers an entry with no URL, and answers more entries than are read
```

```text
Every one of them is reported as GitHub could not be read with nothing recorded, nothing is published, and the proof history is unchanged - the bio verdict already computed is discarded rather than recorded
```

```text
A GitHub problem is reported as a GitHub problem and never as a failed proof, so my standing is never taken away by an outage
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:while\_github\_cannot\_serve\_my\_social\_accounts\_nothing\_is\_recorded

```text
A build that recorded no Bluesky link found for an unreadable second read would fail the store assertion, but a build that skipped a malformed entry and decided on the remaining ones would still pass the no-URL row; the row carries exactly one malformed entry so skipping it would have to record a verdict
```

###### Obligations



##### Covers

P1

P3

```text
A crowded profile: eight Bluesky handles nobody holds, then the same unheld handle listed eight times, then the person's own DID link followed by eight unheld handles
```

```text
At most four handles are ever resolved, the same reference listed eight times is resolved once, a DID link that names the person is compared with no resolution at all, and the verdicts are no usable Bluesky account, no usable Bluesky account and verified from the social accounts
```

```text
A profile crowded with links never turns one check of mine into a flood of requests on the public Bluesky service
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:a\_crowded\_profile\_costs\_at\_most\_four\_handle\_resolutions

```text
A build that resolved handles one at a time but stopped at the fourth without deduplicating would pass the first and third parts; the eight-times-the-same-handle part refuses it, because that must cost exactly one resolution
```

###### Obligations



##### Covers

P1

P2

```text
Thirty-five GitHub profiles generated over the bio naming the signed-in DID, another DID, no DID, or nothing, with nought to five social-accounts entries drawn from a Bluesky DID link for the signed-in DID, a Bluesky DID link for another, the signed-in handle, a stranger handle, a handle nobody holds and a non-Bluesky URL - the three must-include profiles among them as explicit cases - each re-checked through the real binary
```

```text
Every check reads the public profile once and the public social accounts at most once, and not at all when the bio named the signed-in DID; it resolves at most four handles, and none once the bio or a Bluesky DID link already named the signed-in DID
```

```text
Proving my identity costs the public services at most one extra read and a handful of lookups, so re-checking stays cheap for everyone who reads my claim
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:one\_proof\_check\_asks\_github\_at\_most\_once\_more\_and\_not\_at\_all\_when\_my\_bio\_proves\_it

```text
A build that read the social accounts first and the bio afterwards would still satisfy an at-most-two-reads bound; the prediction here is per profile, so a profile whose bio names the signed-in DID must show exactly one request
```

###### Obligations




##### Covers

P4

```text
A link published from a Bluesky social-accounts proof is re-checked with no GitHub credential configured
```

```text
It is verified from the social accounts, the only things asked for are the public profile, the public social accounts, the handle resolution and the DID document, no credential was ever sent, and the published record names the DID, the GitHub account and the two public evidence URLs
```

```text
Anyone can repeat my proof from public data alone, without any token of mine, so my claim is checkable by strangers
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:anyone\_can\_recheck\_my\_proof\_from\_public\_data\_with\_no\_token\_of\_mine

```text
A build that needed a credential only for a private fallback path would still pass, since this run configures none; the recorded request list in the same test pins the four public endpoints and nothing else
```

###### Obligations

None.

##### Covers

P2

```text
Someone reads the GitHub person page of an account whose link is published and whose bio has since stopped naming the DID, while the social accounts still hold the Bluesky link
```

```text
The public profile is read, the social accounts are not, no new proof check is recorded, and the reader still shows the link as verified
```

```text
Someone browsing my GitHub profile can never cost me my verified standing, and never costs the public service an extra request
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:reading\_my\_github\_profile\_alone\_never\_takes\_my\_verified\_standing\_away

```text
A build that recorded a proof from the profile alone when the bio does prove it would still pass, which is intended; what the test refuses is a build that records a refusal from the profile alone, because the recorded history must be unchanged. The sibling observation in the earlier identity-link readers oracle, reading_a_person_never_takes_a_published_links_proof_away_at_one_github_request, adds the exact-request guard: the one public profile read is the whole cost of a person read
```

###### Obligations

None.

##### Covers

P4

```text
An unauthenticated outside reader fetches the live public GitHub profile and social-accounts endpoints and resolves the handle against the live public atproto services, holding no credential of the signer
```

```text
The outside reader reaches the same verdict as the product did
```

```text
A stranger with no account here can repeat my proof against the real public services and get the same answer
```

##### Disposition

NotTested

```text
The oracle drives loopback doubles of both public services, so it cannot show that the live endpoints answer an unauthenticated stranger at all, nor that their live shapes decode. The recorded-fixture contract test pins the shape and the optional scheduled live smoke is the only observation of the live answer; both sit outside this oracle.
```

platform\/DEVOPS\: the required fixture contract test plus the scheduled unauthenticated live smoke named in the design

##### Covers

P4

P1

P2

```text
A link proved by the Bluesky entry of the social accounts, and one proved by the DID in the bio, are shown by the two command-line verification surfaces: the list of linked identities and a re-check
```

```text
Each shown verified line names the DID, the account by its login and by its numeric GitHub id, and exactly one source - the one that proved it, either the bio names the DID or the Bluesky link in the social accounts proved it, never both - while the published record stays unchanged and carries no source
```

```text
I can read which GitHub account, which DID and which one of the two places proved my identity, and a reader has the facts to repeat the check even after I rename my account
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:my\_bluesky\_link\_in\_my\_social\_accounts\_proves\_my\_did\_with\_nothing\_in\_my\_bio

```text
The source is asserted exclusively: the line must name the source that proved the check and must NOT name the other one, which is what containment alone would let through, and both facts must sit on that one line. The third state, a verified line whose check recorded NO source, has no command-line stimulus and is accepted as such: every passing check this binary records carries a source, so only a store row written before that column existed could produce it, and that row is pinned where it is written and read - at the store and at the standing projection - and the sourceless LINE is pinned at the viewer surface, which generates all three states. The command-line branch is one optional value away from the pinned ones; a dedicated pre-change store fixture for it would observe the fixture rather than the product
```

###### Obligations

None.

##### Covers

P1

```text
The recorded response of the live social-accounts endpoint is decoded by the real GitHub adapter, including an entry GitHub labelled Bluesky and one it labelled generic, a body that is not a list, an entry with no URL, and a list longer than is decoded
```

```text
The recorded response decodes into the port values, a Bluesky profile link counts whatever label GitHub put on it, and every malformed or over-long answer is reported as GitHub being unreadable
```

```text
My proof works whatever label GitHub put on my Bluesky link, and a change in GitHub's answer never silently unverifies me
```

##### Disposition

Tested

crates\/adapter\-github\/tests\/social\_accounts\_shape\.rs

```text
The fixture this test decodes is hand-authored in the documented shape, because no live recording of that endpoint exists yet, so the test would still pass if the live answer differed from the documented shape; only a live recording, or the scheduled live smoke, closes that
```

###### Obligations


##### Covers

P3

```text
Each recorded verdict token, including the three new link outcomes and the retired bio tokens, is written and read back
```

```text
Every token decodes to the verdict it names, and the one retired token that is no longer a verdict decodes to nothing
```

```text
A verdict I was shown yesterday still reads as the same verdict after an upgrade, and is never silently read as something else
```

##### Disposition

Tested

crates\/claim\-domain\/src\/identity\_link\.rs \(cargo test \-p claim\-domain identity\_link\)

```text
A build that round-trips every token but renders two of them with the same words would pass; the refusal rows of the public oracle pin the distinct wording of each new outcome
```

###### Obligations



##### Covers

P1

P2

P3

```text
A publish request of the hosted review app whose fresh owner reads are generated over found, unlisted, organisation-owned, renamed, gone and unfinished repositories crossed with the owner bio naming the signer, another DID or nothing, beside nought to three social-accounts entries, and at most one Bluesky link by handle - either one the public resolver answered with the signer DID, or one nothing answered for
```

```text
A permit is minted exactly when the fresh owner is a listed user account and either the bio or a Bluesky link of the social accounts names the signer DID, by DID or by a handle the resolver answered; a planned handle nothing answered for decides nothing at all; when every source was read and none names the DID the refusal says the proof no longer holds and nothing is published or deleted
```

```text
In the review app my suggestions publish from the Bluesky link on my profile exactly as they did from my bio, and a Bluesky outage leaves my card exactly as it was instead of taking my account down
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_repos\_and\_accounts\_core\.rs\:\:core\_rra6\_only\_a\_listed\_user\_owner\_whose\_bio\_holds\_the\_did\_may\_publish

```text
The permit is predicted by a reference rule over the generated reads, so a build that read the social accounts and then ignored them, or that turned an unanswered handle into a refusal, would fail. Each world carries at most one handle-form link, because with two the order of resolution would decide between a proof and an outage and this property states the decision, not the order. What this property cannot see is the effect at the executor, which has its own row
```

###### Obligations






##### Covers

P1

P3

```text
The real local store is driven on the four shapes a stored check can have: a row written before the source column existed, a row carrying the social-accounts source, a row holding an unrecognised token at the same version, and a store written by a newer binary
```

```text
The pre-change row reads back with its verdict and no source, the new row reads back with its source, an unrecognised token makes the read refuse loudly and name the token, and a newer store is refused at open naming both versions before any identity read
```

```text
My history of proofs survives the upgrade, and a store a newer version wrote is refused clearly instead of being half-read
```

##### Disposition

Tested

crates\/adapter\-duckdb\/tests\/identity\_link\_checks\_probe\.rs

```text
A build that defaulted a missing source to the bio would still read the old row as verified; the test requires that row to read back with no source at all
```

###### Obligations






##### Covers

P1

P2

```text
Generated worlds of link records and recorded checks over three DIDs and two accounts, each verified check recording the bio source, the social-accounts source or no source at all, each world read three times: as generated, with every source erased, and with the two sources swapped
```

```text
Which DID is associated, which account reads contested, which rows show a gone proof and which were never checked are identical in all three readings; only the source printed on an associated line differs, and a verified row that recorded no source reads as associated naming none rather than defaulting to the bio
```

```text
Which place proved my DID is something I can read, and never something that changes who I am or what I may publish
```

##### Disposition

Tested

tests\/acceptance\/identity\_link\_core\.rs\:\:l12\_erasing\_every\_recorded\_proof\_source\_changes\_no\_standing

```text
The standing half is observed over the generated world, with the erased and swapped rereadings and the three named worlds as explicit cases. The permit half is carried by the type rather than by an assertion: the person-authority input holds no source field at all, so no permit decision can read one, and a source-blind comparison of permits would be vacuous. A build that printed a source taken from the wrong check would still pass here; the verified-line facts of the public oracle refuse that
```

###### Obligations





##### Covers

P1

P4

```text
Every production source file of the workspace is scanned for the Bluesky host and profile-path literals, and the offline readers and the indexer are scanned for the lookup and GitHub capabilities
```

```text
The admission literals appear only in the pure core and the test support, never in an adapter, a route or a verb, and the offline readers and the indexer reach neither the lookup capability nor any proof rule
```

```text
The rule that decides which link can prove my identity lives in one place, so a future change to a route or an adapter cannot widen it, and listing my identities never reaches out to anyone
```

##### Disposition

Tested

xtask\/tests\/github\_social\_accounts\_architecture\.rs

```text
A build that moved a literal into a helper crate the rule does not scan would pass; the rule scans every production source of every member, which is what the design declares
```

###### Obligations



##### Covers

P1

```text
The construction sites of the social-accounts port value are scanned across the workspace
```

```text
It is built only in the GitHub adapter, the store adapter and the test support, never in the code that consumes it to decide signing
```

```text
What the signing gate decides from is always something that was really read from GitHub, not something the deciding code made up
```

##### Disposition

Tested

xtask\/tests\/review\_app\_architecture\.rs

```text
The rule is a construction-site allowlist, so a caller that obtained a real value and then altered it would pass; the behavioural fail-closed observations of the public oracle cover that side
```

###### Obligations


##### Covers

P1

P3

```text
Generated profiles over the bio naming the signer, another DID, no DID or nothing, crossed with nought to five social-accounts entries and the resolver answering the signer, another DID or no account, each decided once
```

```text
A verdict reads verified exactly when the bio or one of the links read on that very check named the signer DID, with the verdict predicted by a reference rule written independently of the deciding code; no source naming it is never verified
```

```text
Nobody is ever shown as verified for a DID that nothing on their profile actually named on that check
```

##### Disposition

Tested

crates\/claim\-domain\/src\/identity\_link\.rs \(cargo test \-p claim\-domain identity\_link\)

```text
The generated verdict observation is not in this public oracle: its thirty-two worlds predict the GitHub and resolver cost per profile, not the verdict, so a build that decided the wrong verdict at the right cost would pass there. The fixed examples of the refusal and proof tables refuse the obvious wrong verdicts; the generated law itself is authored at this pure-core locator, by craft, exactly as the three admission laws are
```

###### Obligations


##### Covers

P1

P3

```text
Generated profiles carrying nought to eight handle-form Bluesky links, optionally preceded by a DID-form link naming the signer, with the test resolver counting its own calls
```

```text
No check ever resolves more than four handles, and none at all once the bio or a DID-form link already named the signer
```

```text
However many Bluesky links my profile carries, one check of mine never floods the public Bluesky service
```

##### Disposition

Tested

crates\/claim\-domain\/src\/identity\_link\.rs \(cargo test \-p claim\-domain identity\_link\)

```text
The public oracle pins the consequences by example - eight distinct handles cost exactly four, the same handle eight times costs one, a DID-form link first costs none - so a build that broke the cap only for a mix those examples do not show would pass there; the generated law is authored at this pure-core locator, by craft
```

###### Obligations


##### Covers

P3

```text
A failure injected at each read in turn - the profile read, the social-accounts read and each resolution - as a rate limit, a server error, a transport error, a shape error and a resolver outage, plus the resolver answering that no account holds the handle
```

```text
Every unreadable source leaves the proof history untouched and mints no permit, while the no-account answer is a decision that records its verdict
```

```text
An outage never costs me my verified identity, and a handle that really has no account is still answered rather than hidden behind an outage
```

##### Disposition

Tested

crates\/claim\-domain\/src\/identity\_link\.rs \(cargo test \-p claim\-domain identity\_link\)

```text
The public oracle pins the resolver-unreachable, DID-document-failure and six GitHub-trouble cases by example, so a build that failed open only at an injection point those examples do not reach would pass there; the generated injection law is authored at this pure-core locator, by craft
```

###### Obligations



##### Covers

P2

```text
A GitHub bio in which the signer DID appears only inside a longer string - extended by a character, prefixed, truncated or in capitals - rather than as a standalone delimited token
```

```text
None of them verifies: only a delimited byte-equal DID token proves the account
```

```text
A DID buried inside other text on my profile never verifies me, and nobody is verified by a DID that merely contains theirs
```

##### Disposition

Tested

crates\/review\-domain\/src\/ownership\.rs\:\:only\_a\_delimited\_byte\_equal\_did\_token\_verifies \(cargo test \-p review\-domain\)

```text
This is the unchanged guardrail over the one bio matcher, already satisfied, so it proves nothing about the new social-accounts source; the DID-resemblance rows of the public oracle carry the same rule for the link form
```

###### Obligations

None.

##### Covers

P4

P1

P2

```text
A verified link is rendered on a viewer person page, over generated logins, account numbers and check ages, with its deciding check having recorded the bio, the social accounts, or no source at all
```

```text
The line names the DID and the account by its number, and names which source proved it in the one wording both the viewer and the command line read - exactly when a source was recorded, and no source phrase at all when none was
```

```text
A reader looking at my page sees which GitHub account, which DID and which place proved it, and sees no invented source for a proof made before that was recorded
```

##### Disposition

Tested

tests\/acceptance\/viewer\_linked\_identity\_invariants\.rs\:\:a\_verified\_viewer\_line\_names\_the\_account\_number\_and\_the\_source\_that\_proved\_it

```text
A build that printed a source taken from another check would still pass, since the property sets one standing at a time; the display-only law at the standing projection and the public oracle's own verified lines carry that. The parity property beside it reads the same three source states through both renderers, so the two wordings cannot drift apart
```

###### Obligations


##### Covers

P1

P3

```text
Three publish confirmations of the hosted review app over its real HTTP surface: the owner's own Bluesky link in the social accounts with no DID left in the bio; the same world while the public resolution cannot be reached; and a world where the only Bluesky link names somebody else and the bio names nobody
```

```text
The first writes the claim and leaves the account verified; the second writes nothing and leaves the account verified, its card exactly as it was; the third writes nothing and marks the account unverified
```

```text
My suggestions publish from the Bluesky link on my profile, a Bluesky outage never costs me my verified account, and only a proof that really stopped holding takes it away
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_publish\_permit\_alone\.rs\:\:a\_bluesky\_resolution\_that\_could\_not\_be\_reached\_writes\_nothing\_and\_unverifies\_nobody

```text
The outage world would write nothing for any reason, including a confirmation that never reached the gate; the decided-refusal world beside it reaches the same gate through the same steps and does mark the account unverified, so the two are distinguished by the effect and not by the absence of one. What these three cannot see is the refusal variant the gate returned, which the law's own locator pins
```

###### Obligations



##### Covers

P1

P4

```text
A publish confirmation of the hosted review app whose owner proves only by the Bluesky link in their social accounts, with no DID anywhere in the bio, and the same proof source read by the command line for the same account
```

```text
The publish writes the claim and leaves the account verified, exactly as the command line verifies that same account from that same link - the gate and the command line never disagree on a handle-form world
```

```text
Wherever I prove my identity, the app and the command line agree: the Bluesky link on my profile works in both or in neither
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_publish\_permit\_alone\.rs\:\:a\_repo\_publishes\_from\_the\_owners\_bluesky\_link\_alone\_with\_no\_did\_in\_the\_bio

```text
This observes the publish side; the command-line side of the same world is the public oracle's own handle-form proof. A build whose gate and command line both read the link but disagreed on some other world would still pass both, which is why the agreement itself is a law at its own locator over generated worlds
```

###### Obligations



##### Covers

P3

```text
An owner of the hosted review app confirms a publish after the DID left the bio of an account that lists no Bluesky profile link
```

```text
The page says nothing was published, names the account, says that it neither names the DID in its bio nor lists a Bluesky link that resolves to it, and tells the owner to add the Bluesky profile link to the GitHub social accounts or to put the DID back while that fallback stands, verify, then publish again; and nothing is written
```

```text
When my publish is refused I read which account failed and both ways I can fix it, not only the one that is on its way out
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_repos\_and\_accounts\_several\.rs\:\:a\_bio\_edited\_between\_preview\_and\_confirm\_stops\_the\_publish

```text
A page that named only the bio route would fail, and so would one that asked the owner to tidy a link they pasted. Every refusal surface of this proof now owes the same two-source wording, the ownership-verify refusals and the account-list line included: the corrected premise is that every proof path looks for the Bluesky link, so a refusal reached after a link WAS found and failed names a place the owner never used and hides the one she did - wrong, not merely incomplete - which is why my earlier judgement to leave those four is superseded and their pins have moved with the new text
```

###### Obligations

None.

##### Covers

P3

```text
An owner of the hosted review app opens the repo list of an account whose proof no longer holds
```

```text
The card says the account no longer proves the DID, naming both places that were checked - its bio does not name it and its social accounts list no Bluesky link that resolves to it - tells the owner to add the Bluesky profile link or put the DID back while that fallback stands, then verify, and shows no repo list until then
```

```text
When my account stops proving my DID I read which of the two places failed and both ways to fix it, in the place where I would fix it
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_repos\_and\_accounts\.rs\:\:an\_account\_that\_needs\_re\_verifying\_shows\_no\_repo\_list

```text
A card naming only the bio route would fail, and so would one that asked the owner to tidy a link they pasted or claimed a Bluesky handle does not exist. What it does not pin is the refusal page of the publish path, which carries the same two-source promise in its own words and has its own row
```

###### Obligations

None.

##### Covers

P3

```text
An owner of the hosted review app scans again while one of her accounts, which lists no Bluesky profile link, has lost the DID from its bio, and again when no account of hers proves it
```

```text
The scan summary names that account, says it no longer proves the DID because neither its bio nor a Bluesky link in its social accounts does, and tells her to add the Bluesky profile link to its GitHub social accounts or put the DID back while that fallback stands, then verify; its repos are not read and its suggestions hide, while a passing account's stay shown
```

```text
When a scan skips one of my accounts I read why in both places that were checked, and both ways to fix it, right where the skipped account is named
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_repos\_and\_accounts\_several\.rs\:\:an\_account\_that\_fails\_its\_check\_is\_skipped\_named\_and\_hidden

```text
A summary naming only the bio would fail, for one account and for all of them. The sibling scenario where every account fails pins the same sentence per account, so a build that got it right for one and wrong for the rest would fail too. Not pinned here: the account-step alert that explains a stale link, whose two-source rewording has not landed yet
```

###### Obligations

None.

##### Covers

P3

```text
An owner of the hosted review app scans again after the DID left the bio of the account her queue is signed in against, which lists no Bluesky profile link
```

```text
The queue says that account no longer proves her DID in neither its bio nor a Bluesky link among its social accounts, so nothing was scanned; her published claims are untouched and her pending suggestions are hidden until she re-verifies; and it offers both ways back - add the Bluesky profile link to that profile's social accounts, or put the DID back in its bio while that fallback stands - beside the separate case of an account that changed hands
```

```text
When my own account stops proving me, my queue tells me nothing was lost, which two places were checked, both ways to fix it, and what to do instead if that account is no longer mine
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_lifecycle\.rs\:\:a\_failed\_re\_check\_blocks\_the\_scan\_and\_keeps\_published\_claims\_untouched

```text
An alert naming only the bio route would fail, and so would one that dropped the changed-hands case, which names a different situation rather than a second source. What it does not pin is the instructions paragraph a new owner reads before any check has run, which carries no refusal and no pin
```

###### Obligations

None.

##### Covers

P1

P3

```text
An owner of the hosted review app whose GitHub bio names no DID, but whose social accounts hold her own Bluesky profile link, enters her GitHub username and presses Verify; then she presses Verify again with her bio still empty; then again while the public resolution cannot be reached; and separately an owner whose only Bluesky link proves somebody else presses Verify
```

```text
The link alone verifies the account and it reads as hers on the GitHub step; pressing Verify again leaves it verified; after an outage the account is still listed as verified, its card exactly as it was, with nothing said about a lost proof; and the owner whose link proves somebody else is not verified and reads a refusal naming both places that were checked, the link first, never the bio alone
```

```text
I can prove my GitHub account with the Bluesky link on my profile and nothing in my bio, a Bluesky outage leaves my account exactly as it was, and when my link proves somebody else I am told about the link rather than sent to my bio
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_sign\_in\_and\_ownership\.rs\:\:an\_owner\_whose\_bluesky\_link\_proves\_her\_did\_verifies\_with\_nothing\_in\_her\_bio

```text
A route that verified from the link but un-verified on the next press, or on an outage, would pass the first scenario alone; the three companions refuse each of those. The outage case reads the account list POSITIVELY - still listed, still verified - so a blank page or an error cannot satisfy it through negatives, which is the vacuity it would otherwise have had. The refusal case asserts both places on the refusal itself and also refuses the old bio-only sentence by name, because the page's own instructions paragraph names both sources for every reader and would satisfy a positive phrase check by itself
```

###### Obligations


##### Covers

P3

```text
A published link is re-checked while the bio names one stranger's DID and the only Bluesky link of the social accounts proves a second stranger
```

```text
The re-check refuses as a link naming someone else's DID, names the DID that link proved, names the different DID the bio holds, and offers both ways back - the Bluesky link in the social accounts, and the bio while that fallback stands
```

```text
When nothing on my profile proves me I read what each place actually held, including which DID is there instead of mine, so I can see what to change
```

##### Disposition

Tested

tests\/acceptance\/github\_proof\_social\_accounts\.rs\:\:a\_refusal\_names\_what\_each\_place\_held\_the\_link\_and\_the\_bio\_alike

```text
A refusal that said only someone else's DID without naming it would pass a token-and-phrase check; this one requires both DIDs to be printed. It does not pin which of the two places is named first, nor the sentence that offers the bio route, only that each place reports what it held and that both routes are offered
```

###### Obligations



## Expectations

### Rows

#### E1

##### Promises

P1

```text
A user who has added their Bluesky profile link to the GitHub profile 'social accounts' section, with no DID text anywhere in their bio, sees their DID verified.
```

```text
The oracle of P1 does not see real GitHub's actual social-accounts response for a real account: the field shape, which link forms GitHub stores and how it rewrites them, or whether that section is readable at all without authentication. It also does not see real public atproto resolution of the linked handle.
```

yes

None.

None.

#### E2

##### Promises

P1

P3

```text
When the Bluesky link in the social accounts section resolves to a DID other than the signed-in one, the signed-in DID is not verified.
```

```text
The oracle does not see real atproto handle resolution over real time: a handle that resolved to one DID when the link was added and later points at a different DID, nor real resolution failures, timeouts or stale directory answers. It cannot show what a user is told in those cases.
```

yes

None.

None.

#### E3

##### Promises

P1

```text
A Bluesky profile link in the forms a user actually copies from the app - by handle, by custom-domain handle, or by DID, with or without a trailing slash, trailing text or query - counts as the same proof.
```

```text
The oracle does not see the full set of URL forms real GitHub accepts and stores in social accounts, nor the forms real users paste. A fixture list of link shapes cannot show that the shape a given user has is accepted.
```

yes

None.

None.

#### E4

##### Promises

P1

```text
A profile that lists several social accounts, one of which is the Bluesky profile link, verifies: the user need not remove their other links or list the Bluesky one first.
```

```text
The oracle does not see how many links real GitHub returns, in what order, or how a real profile mixes platforms. One crafted multi-link fixture cannot show that order and position never matter.
```

yes

None.

None.

#### E5

##### Promises

P2

```text
A user who proved the old way, with the DID pasted in their GitHub bio and no Bluesky social-accounts link, is still verified and need do nothing after this change.
```

```text
The oracle does not see real bio text as users wrote it - markdown, links, emoji, line breaks, zero-width or non-breaking characters around the DID - and does not see whether users already verified under the old rule were actually re-checked rather than trusted from stored state.
```

yes

None.

None.

#### E6

##### Promises

P2

P1

```text
When the social accounts section holds no Bluesky link, or one that does not prove the DID, but the bio holds the DID token, the user is still verified: the bio is tried when the social accounts do not prove it.
```

```text
The oracle does not see a real profile that has social links for other platforms only, nor a real link whose resolution fails at the moment of the check; it cannot show that a failed social-accounts lookup falls back rather than refuses outright.
```

yes

None.

None.

#### E7

##### Promises

P2

P3

```text
A DID that appears in the bio only inside a longer string, and not as a standalone token, does not verify.
```

```text
P2 says 'exact token' but never defines, in terms a user can read, which surrounding characters break a token. The oracle does not see the separators real GitHub bios and their rendering produce, nor case differences or did:plc versus did:web forms; it only sees the separators the test author chose.
```

yes

None.

None.

#### E8

##### Promises

P1

P2

```text
When both the social-accounts link and the bio DID are present and agree, the user is verified and sees no conflict, duplicate-proof or double-source error.
```

```text
The oracle does not see the mixed profile state that real users pass through during migration, and cannot show which source a real profile hits first or that the second source is harmless when the first already proved the DID.
```

yes

None.

None.

#### E9

##### Promises

P1

P2

P3

```text
When the bio names one DID and the social-accounts link resolves to a different DID, the user is never silently verified for a DID they did not prove: they are told which DID was proved, or refused.
```

```text
No supplied promise decides the conflicting-sources case, so no oracle of P1, P2 or P3 is obliged to see it; the oracle sees neither the resulting verdict nor the text a user reads when the two sources disagree.
```

no

None.

None.

#### E10

##### Promises

P3

```text
When neither the social accounts section nor the bio proves the DID, the user is not verified: the attempt is refused rather than passing or hanging.
```

```text
The oracle does not see whether the refusal reaches the user in the surface they actually use, and does not see a real unreachable GitHub or atproto endpoint, so it cannot show that an outage is reported as such instead of as a failed proof.
```

yes

None.

None.

#### E11

##### Promises

P3

```text
The refusal a user reads names what was found in each place that was checked - which social links were seen or that there were none, and that the bio held no DID token - and says what to add to pass.
```

```text
The oracle does not see the exact wording a user reads, nor whether that wording is understandable and actionable; a check can pass on a substring or code while the message a user receives is empty, truncated, jargon, or names a place the user cannot find in GitHub's settings.
```

yes

None.

None.

#### E12

##### Promises

P3

P4

```text
The refusal shows only facts the user had already made public: it does not print the signer's token, session, or any private account data.
```

```text
P3 promises only that the verdict names what was found, so its oracle is not obliged to see what else the refusal prints. The oracle does not see the full real refusal output for a real account, where extra fields, request echoes or logs can appear.
```

no

None.

None.

#### E13

##### Promises

P4

```text
An outside party with no account here and no access to the signer's token, fetching the public GitHub profile and resolving the DID from the public atproto source itself, reaches the same verdict.
```

```text
The oracle does not see an independent reader on live public endpoints; a re-check run inside the product, over its own stored copy or recorded fixtures, cannot show that the public data alone is sufficient, nor that real public endpoints answer an unauthenticated stranger.
```

yes

yes

```text
An unauthenticated run against live public GitHub and atproto endpoints, from a session holding no signer token, against a public fixture account.
```

#### E15

##### Promises

P4

```text
A reader who re-checks later is told that the proof is as of the time it was made, so a profile or handle changed afterwards does not read as a silent contradiction.
```

```text
P4 promises only that a reader can re-check, not that the result is time-qualified, so its oracle need not see this at all. The oracle also does not see a handle or profile re-pointed over real elapsed time; a re-check against one fixed snapshot cannot show it.
```

no

None.

None.

#### E16

##### Promises

P4

```text
A reader is told the facts needed to repeat the proof, and which source proved it, on the surface they actually read: the verdict a user reads from `openlore identity verify` and `openlore identity list` names the GitHub login, the account number, the DID and which source proved it - the Bluesky link in the social accounts, or the bio token - and the published record carries the GitHub account, the DID and the public evidence URLs an outside reader needs to redo the check against both places.
```

```text
P4 promises that a reader can re-check, not that a source marker travels on the wire, and the recorded product decision keeps the proving source off the published record; so no oracle of P4 is obliged to see a source field there. The oracle does not see whether the published record is reachable by an outside reader at all, nor whether real public endpoints impose authentication or rate limits that stop a reader from repeating the check. It also does not see the localhost read-only viewer, which is not a surface an outside reader can reach and which this row therefore does not require: observed on the current build, its claims table shows the DID, github:<login> and the record CID, but neither the account number nor the proving source, and it serves no identity page.
```

yes

no

None.

## Charter

None.

## Examination

### E1

met

#### Observations

```text
Real GitHub account over live endpoints on the current build (openlore 0.2.0 built from tree 1144ce5; no GitHub API base or atproto base override, no GitHub token, no PDS credential, throwaway store in examiner scratch, signed-in DID did:plc:ragtjsm2j2vknwkz3zp4oxrd which is the DID that account's own Bluesky link resolves to). `openlore identity link github pfrazee --yes` -> "github:pfrazee is linked and verified locally, but your repo host could not be reached (PDS unreachable: ... https://placeholder.invalid/...); nothing published. The signed link is kept: retry with `openlore claim publish bafyreifopr2nrrjlunngkdmeayq3wvkjlhdsqzkuw4plvyh2rzv733zfru` once it is reachable". `openlore identity list` -> "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:pfrazee (account 1270099) - verified today; the Bluesky link in the social accounts proved it (record bafyreifopr...)". `openlore identity verify --github pfrazee` -> "github:pfrazee (did:plc:ragtjsm2j2vknwkz3zp4oxrd, account 1270099): verified - the Bluesky link in the social accounts proved it". That account's bio holds no DID anywhere, so only the social-accounts section can have proved it.

```

```text
Live public GitHub read by an unauthenticated stranger (plain curl, generic User-Agent, no GitHub token, no account in the product): GET https://api.github.com/users/pfrazee -> HTTP 200 with bio "Developer at Bluesky" (no DID text) and id 1270099; GET https://api.github.com/users/pfrazee/social_accounts -> HTTP 200 [{"provider":"bluesky","url":"https://bsky.app/profile/pfrazee.com"}]. The real social-accounts section is a JSON array of {"provider","url"} and GitHub stores the Bluesky link in canonical https://bsky.app/profile/<handle> form. GET /users/devinivy/social_accounts -> [{"provider":"twitter",...},{"provider":"bluesky","url":"https://bsky.app/profile/divy.zone"}], so on a real profile the Bluesky link is not necessarily first. GET /rate_limit reports core limit 60 per hour for an unauthenticated reader (remaining 50 at the time of the run).

```

```text
Link-form matrix on the current build, examiner-owned loopback GitHub fixtures (my own profiles on 127.0.0.1) with LIVE public atproto resolution, signed-in DID did:plc:ragtjsm2j2vknwkz3zp4oxrd and a bio holding no DID in every case. All seven forms verified, each reading "verified today; the Bluesky link in the social accounts proved it": https://bsky.app/profile/pfrazee.com; the same with a trailing slash; the same with ?utm_source=app; http:// instead of https://; https://BSKY.APP/profile/PFRAZEE.com (upper-case host and handle); https://www.bsky.app/profile/pfrazee.com; and the DID form https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd. pfrazee.com is itself a custom-domain handle, not a *.bsky.social one. Each run read exactly /users/<login> and /users/<login>/social_accounts.

```

### E2

met

#### Observations

```text
Verbatim refusal wording on the current build (tree 1144ce5), every refusal class, each naming what EACH checked place held and offering both routes to pass. Nothing proved, bio has text but no DID: "openlore identity link: github:f17 is not linked (link_absent): no Bluesky profile link in the social accounts, and the bio names no DID; put your Bluesky profile link in the social accounts of your GitHub profile (only the first 4 Bluesky links there are read), or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Account with no public bio at all (bio null): the same with "and the bio names no DID (the account has no public bio)". Bio naming another DID: "and the bio names a different DID (did:plc:ragtjsm2j2vknwkz3zp4oxrdrey)" - the exact string that was read is shown. Social link resolving elsewhere: "github:f18 is not linked (link_different_did): the Bluesky link names someone else's DID (did:plc:l3rouwludahu3ui3bt66mfvj), and the bio names no DID; the Bluesky link in your social accounts must name this DID (only the first 4 Bluesky links there are read), and the DID form needs no resolver at all: https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd - or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Unresolvable handle: "github:f19 is not linked (handle_unresolved): the Bluesky handle does not resolve to a usable Bluesky account, and the bio names no DID; ..." with the same two arms. Each refusal exits 1, says "nothing published, nothing recorded", and leaves `identity list` at "No linked identities." The named places match what a user can find in GitHub's own settings: the profile bio and the social accounts of the GitHub profile.

```

```text
Live public atproto resolution by an unauthenticated stranger: GET https://public.api.bsky.app/xrpc/com.atproto.identity.resolveHandle?handle=pfrazee.com -> HTTP 200 {"did":"did:plc:ragtjsm2j2vknwkz3zp4oxrd"}; GET https://plc.directory/did:plc:ragtjsm2j2vknwkz3zp4oxrd -> HTTP 200 with alsoKnownAs ["at://pfrazee.com"], so the DID document names the handle back. Also resolved divy.zone -> did:plc:l3rouwludahu3ui3bt66mfvj, used as the "someone else's DID" case. No token of any kind was presented.

```

### E3

met

#### Observations

```text
Link-form matrix on the current build, examiner-owned loopback GitHub fixtures (my own profiles on 127.0.0.1) with LIVE public atproto resolution, signed-in DID did:plc:ragtjsm2j2vknwkz3zp4oxrd and a bio holding no DID in every case. All seven forms verified, each reading "verified today; the Bluesky link in the social accounts proved it": https://bsky.app/profile/pfrazee.com; the same with a trailing slash; the same with ?utm_source=app; http:// instead of https://; https://BSKY.APP/profile/PFRAZEE.com (upper-case host and handle); https://www.bsky.app/profile/pfrazee.com; and the DID form https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd. pfrazee.com is itself a custom-domain handle, not a *.bsky.social one. Each run read exactly /users/<login> and /users/<login>/social_accounts.

```

### E4

met

#### Observations

```text
Several social accounts with the Bluesky link last: fixture returning [twitter, linkedin, bluesky https://bsky.app/profile/pfrazee.com] with a bio holding no DID verified on the current build - "verified today; the Bluesky link in the social accounts proved it". Nothing had to be removed or reordered. Live GitHub itself returns the Bluesky link in second position for the real account devinivy, so this ordering is real and not only a fixture. The product's own refusal text states "only the first 4 Bluesky links there are read"; GitHub's profile form admits at most four social accounts in total.

```

```text
Live public GitHub read by an unauthenticated stranger (plain curl, generic User-Agent, no GitHub token, no account in the product): GET https://api.github.com/users/pfrazee -> HTTP 200 with bio "Developer at Bluesky" (no DID text) and id 1270099; GET https://api.github.com/users/pfrazee/social_accounts -> HTTP 200 [{"provider":"bluesky","url":"https://bsky.app/profile/pfrazee.com"}]. The real social-accounts section is a JSON array of {"provider","url"} and GitHub stores the Bluesky link in canonical https://bsky.app/profile/<handle> form. GET /users/devinivy/social_accounts -> [{"provider":"twitter",...},{"provider":"bluesky","url":"https://bsky.app/profile/divy.zone"}], so on a real profile the Bluesky link is not necessarily first. GET /rate_limit reports core limit 60 per hour for an unauthenticated reader (remaining 50 at the time of the run).

```

### E5

met

#### Observations

```text
Bio-only proof (the migration fallback) on the current build: fixture with bio "philosopher. did:plc:ragtjsm2j2vknwkz3zp4oxrd" and social accounts [] verified - "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:f9 (account 4242) - verified today; the bio names the DID". A bio written the way users write it also verified: markdown bold, the DID inside backticks, a newline, a URL, and a non-breaking space, an em dash and an emoji after it. The fixture request log for both shows ONLY GET /users/<login>; the social-accounts endpoint was never called. `openlore identity verify --github f9` made a second, fresh GET /users/f9 and re-reported "verified - the bio names the DID", so the re-check reads GitHub again instead of trusting stored state.

```

### E6

met

#### Observations

```text
Social accounts do not prove it but the bio does - three variants on the current build, every one verified with "verified today; the bio names the DID" and nothing refused: (a) a profile whose only social link is a twitter one, with the DID in the bio; (b) a profile whose Bluesky link names a handle that genuinely does not resolve against live atproto (nope-xyz-9k.openlore-test.invalid), with the DID in the bio; (c) the same profile with the atproto base pointed at an unreachable https host, so the resolver call fails outright, with the DID in the bio. In each case the fixture log shows only GET /users/<login>: the bio is read first, so a failing or absent social-accounts proof never blocks a user whose bio proves the DID.

```

### E7

met

#### Observations

```text
Bio DID not a standalone token, and a case difference - both refused on the current build with nothing recorded: (a) bio "philosopher did:plc:ragtjsm2j2vknwkz3zp4oxrdrey the second" with no social accounts -> "github:f15 is not linked (link_absent): no Bluesky profile link in the social accounts, and the bio names a different DID (did:plc:ragtjsm2j2vknwkz3zp4oxrdrey); ... nothing published, nothing recorded", `identity list` -> "No linked identities."; (b) bio holding the DID in upper case -> "... and the bio names no DID; ... nothing published, nothing recorded", again nothing recorded. Neither verified.

```

### E8

met

#### Observations

```text
Both sources present and agreeing, current build: fixture with bio "philosopher did:plc:ragtjsm2j2vknwkz3zp4oxrd" and social accounts [bluesky https://bsky.app/profile/pfrazee.com] resolving to that same DID. `identity link` verified; `identity list` -> "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:f13 (account 4242) - verified today; the bio names the DID"; `identity verify --github f13` -> "verified - the bio names the DID". No conflict, duplicate-proof or double-source message of any kind, and the log shows one GET /users/f13 per command with no social-accounts call.

```

### E9

met

#### Observations

```text
Conflicting sources, current build: fixture with bio "philosopher did:plc:ragtjsm2j2vknwkz3zp4oxrd" (the signed-in DID) and a social-accounts Bluesky link https://bsky.app/profile/divy.zone, which live atproto resolves to the different DID did:plc:l3rouwludahu3ui3bt66mfvj. Result: verified, with `identity list` reading "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:f14 (account 4242) - verified today; the bio names the DID (record bafyreib6k5wjv6etjbiw643tnne25e7uvg5dea5zs2yz7dotzpe2d5rduq)". The DID stated is exactly the one the bio proved and the verdict names its source; no DID the user did not prove was ever verified. The user is not told that the social-accounts link points at another DID.

```

### E10

met

#### Observations

```text
Verbatim refusal wording on the current build (tree 1144ce5), every refusal class, each naming what EACH checked place held and offering both routes to pass. Nothing proved, bio has text but no DID: "openlore identity link: github:f17 is not linked (link_absent): no Bluesky profile link in the social accounts, and the bio names no DID; put your Bluesky profile link in the social accounts of your GitHub profile (only the first 4 Bluesky links there are read), or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Account with no public bio at all (bio null): the same with "and the bio names no DID (the account has no public bio)". Bio naming another DID: "and the bio names a different DID (did:plc:ragtjsm2j2vknwkz3zp4oxrdrey)" - the exact string that was read is shown. Social link resolving elsewhere: "github:f18 is not linked (link_different_did): the Bluesky link names someone else's DID (did:plc:l3rouwludahu3ui3bt66mfvj), and the bio names no DID; the Bluesky link in your social accounts must name this DID (only the first 4 Bluesky links there are read), and the DID form needs no resolver at all: https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd - or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Unresolvable handle: "github:f19 is not linked (handle_unresolved): the Bluesky handle does not resolve to a usable Bluesky account, and the bio names no DID; ..." with the same two arms. Each refusal exits 1, says "nothing published, nothing recorded", and leaves `identity list` at "No linked identities." The named places match what a user can find in GitHub's own settings: the profile bio and the social accounts of the GitHub profile.

```

```text
Outage reported as an outage rather than as a failed proof, current build: with the atproto base pointed at an unreachable https host and a profile whose only proof is its social-accounts Bluesky link, `identity link github f1 --yes` printed "openlore identity link: Bluesky handle resolution could not be reached for github:f1 (error sending request for url (https://atproto-unreachable-9k.openlore-test.invalid/xrpc/com.atproto.identity.resolveHandle?handle=pfrazee.com)); nothing recorded, your link is unchanged. The DID form of your profile link needs no resolver: https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd", and `identity list` stayed "No linked identities." No run of any case hung; every command returned inside its 60-90 s timeout.

```

### E11

met

#### Observations

```text
Verbatim refusal wording on the current build (tree 1144ce5), every refusal class, each naming what EACH checked place held and offering both routes to pass. Nothing proved, bio has text but no DID: "openlore identity link: github:f17 is not linked (link_absent): no Bluesky profile link in the social accounts, and the bio names no DID; put your Bluesky profile link in the social accounts of your GitHub profile (only the first 4 Bluesky links there are read), or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Account with no public bio at all (bio null): the same with "and the bio names no DID (the account has no public bio)". Bio naming another DID: "and the bio names a different DID (did:plc:ragtjsm2j2vknwkz3zp4oxrdrey)" - the exact string that was read is shown. Social link resolving elsewhere: "github:f18 is not linked (link_different_did): the Bluesky link names someone else's DID (did:plc:l3rouwludahu3ui3bt66mfvj), and the bio names no DID; the Bluesky link in your social accounts must name this DID (only the first 4 Bluesky links there are read), and the DID form needs no resolver at all: https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd - or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Unresolvable handle: "github:f19 is not linked (handle_unresolved): the Bluesky handle does not resolve to a usable Bluesky account, and the bio names no DID; ..." with the same two arms. Each refusal exits 1, says "nothing published, nothing recorded", and leaves `identity list` at "No linked identities." The named places match what a user can find in GitHub's own settings: the profile bio and the social accounts of the GitHub profile.

```

### E12

met

#### Observations

```text
Secret-leak scan of every link, list and verify output across the whole current-build run (about 30 invocations, success and refusal): zero occurrences of the 64-hex signing seed supplied in the environment and zero occurrences of the app-password string passed to `openlore init`. The output carries only the GitHub login, the signed-in DID, the GitHub account number, a public bsky.app profile URL, the local store/config path, the resolver or PDS URL that was called, and a record CID - facts the user had already made public or the user's own local paths. No session, cookie, header echo or account data beyond the public profile appeared.

```

```text
Verbatim refusal wording on the current build (tree 1144ce5), every refusal class, each naming what EACH checked place held and offering both routes to pass. Nothing proved, bio has text but no DID: "openlore identity link: github:f17 is not linked (link_absent): no Bluesky profile link in the social accounts, and the bio names no DID; put your Bluesky profile link in the social accounts of your GitHub profile (only the first 4 Bluesky links there are read), or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Account with no public bio at all (bio null): the same with "and the bio names no DID (the account has no public bio)". Bio naming another DID: "and the bio names a different DID (did:plc:ragtjsm2j2vknwkz3zp4oxrdrey)" - the exact string that was read is shown. Social link resolving elsewhere: "github:f18 is not linked (link_different_did): the Bluesky link names someone else's DID (did:plc:l3rouwludahu3ui3bt66mfvj), and the bio names no DID; the Bluesky link in your social accounts must name this DID (only the first 4 Bluesky links there are read), and the DID form needs no resolver at all: https://bsky.app/profile/did:plc:ragtjsm2j2vknwkz3zp4oxrd - or put your DID in the bio while that fallback stands; nothing published, nothing recorded". Unresolvable handle: "github:f19 is not linked (handle_unresolved): the Bluesky handle does not resolve to a usable Bluesky account, and the bio names no DID; ..." with the same two arms. Each refusal exits 1, says "nothing published, nothing recorded", and leaves `identity list` at "No linked identities." The named places match what a user can find in GitHub's own settings: the profile bio and the social accounts of the GitHub profile.

```

### E13

met

#### Observations

```text
Independent outside-party re-check on the current build, done by the examiner with plain curl from a session holding no signer token, no GitHub token and no account in the product: /users/pfrazee shows a bio with no DID, /users/pfrazee/social_accounts shows https://bsky.app/profile/pfrazee.com, public atproto resolveHandle maps pfrazee.com to did:plc:ragtjsm2j2vknwkz3zp4oxrd, and the public DID document names at://pfrazee.com back. That is the same verdict the product reached for the same account in the same run - verified, proved by the Bluesky link in the social accounts - reached from public data alone, and the public endpoints answered an unauthenticated stranger. Limitation observed on the product's own re-check verb: in a store whose local signing identity is not available, `openlore identity verify --github pfrazee` refuses to start with "failed to construct adapter wiring: loading identity from keychain: keychain unreachable: No matching entry found in secure storage", so a stranger must either use the public endpoints directly, as above, or hold a local identity of their own; neither needs the signer's token. The unauthenticated reader is capped at 60 GitHub requests per hour.

```

```text
Live public GitHub read by an unauthenticated stranger (plain curl, generic User-Agent, no GitHub token, no account in the product): GET https://api.github.com/users/pfrazee -> HTTP 200 with bio "Developer at Bluesky" (no DID text) and id 1270099; GET https://api.github.com/users/pfrazee/social_accounts -> HTTP 200 [{"provider":"bluesky","url":"https://bsky.app/profile/pfrazee.com"}]. The real social-accounts section is a JSON array of {"provider","url"} and GitHub stores the Bluesky link in canonical https://bsky.app/profile/<handle> form. GET /users/devinivy/social_accounts -> [{"provider":"twitter",...},{"provider":"bluesky","url":"https://bsky.app/profile/divy.zone"}], so on a real profile the Bluesky link is not necessarily first. GET /rate_limit reports core limit 60 per hour for an unauthenticated reader (remaining 50 at the time of the run).

```

```text
Live public atproto resolution by an unauthenticated stranger: GET https://public.api.bsky.app/xrpc/com.atproto.identity.resolveHandle?handle=pfrazee.com -> HTTP 200 {"did":"did:plc:ragtjsm2j2vknwkz3zp4oxrd"}; GET https://plc.directory/did:plc:ragtjsm2j2vknwkz3zp4oxrd -> HTTP 200 with alsoKnownAs ["at://pfrazee.com"], so the DID document names the handle back. Also resolved divy.zone -> did:plc:l3rouwludahu3ui3bt66mfvj, used as the "someone else's DID" case. No token of any kind was presented.

```

```text
Real GitHub account over live endpoints on the current build (openlore 0.2.0 built from tree 1144ce5; no GitHub API base or atproto base override, no GitHub token, no PDS credential, throwaway store in examiner scratch, signed-in DID did:plc:ragtjsm2j2vknwkz3zp4oxrd which is the DID that account's own Bluesky link resolves to). `openlore identity link github pfrazee --yes` -> "github:pfrazee is linked and verified locally, but your repo host could not be reached (PDS unreachable: ... https://placeholder.invalid/...); nothing published. The signed link is kept: retry with `openlore claim publish bafyreifopr2nrrjlunngkdmeayq3wvkjlhdsqzkuw4plvyh2rzv733zfru` once it is reachable". `openlore identity list` -> "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:pfrazee (account 1270099) - verified today; the Bluesky link in the social accounts proved it (record bafyreifopr...)". `openlore identity verify --github pfrazee` -> "github:pfrazee (did:plc:ragtjsm2j2vknwkz3zp4oxrd, account 1270099): verified - the Bluesky link in the social accounts proved it". That account's bio holds no DID anywhere, so only the social-accounts section can have proved it.

```

### E15

met

#### Observations

```text
Time qualification of the proof on the current build, the same live-account store read at three clock settings: "verified today" on the day of the check; "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:pfrazee (account 1270099) - verified 2 days ago; the Bluesky link in the social accounts proved it (record bafyreifopr...)" two days later; and "verified 89 days ago; the Bluesky link in the social accounts proved it; re-check with `openlore identity verify` (record bafyreifopr...)" after 89 days. Every reading is stated as of the time the proof was made, and a stale proof adds the re-check instruction instead of asserting a current fact. The clock was moved with the product's own clock variable, not over real elapsed time.

```

### E16

met

#### Observations

```text
Both proof sources in one store, read on the surfaces a user actually reads, current build (tree 1144ce5). A single store holds two links made against examiner-owned loopback GitHub profiles with live atproto resolution: socialacct (bio with no DID, social accounts [bluesky https://bsky.app/profile/pfrazee.com], GitHub id 9001) and bioacct (bio "philosopher did:plc:ragtjsm2j2vknwkz3zp4oxrd", no social accounts, GitHub id 9002). `openlore identity list` printed two lines: "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:socialacct (account 9001) - verified today; the Bluesky link in the social accounts proved it (record bafyreibqzqq5fnqpq7mobmuwfiln37h27bbqzopu3klzmko4vmvpcy76ie)" and "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:bioacct (account 9002) - verified today; the bio names the DID (record bafyreib23edgdq6p6jcrcssoyu6jyfz337x3fho6pnbnmt3wink6qe2edu)". `openlore identity verify` printed "github:socialacct (did:plc:ragtjsm2j2vknwkz3zp4oxrd, account 9001): verified - the Bluesky link in the social accounts proved it" and "github:bioacct (did:plc:ragtjsm2j2vknwkz3zp4oxrd, account 9002): verified - the bio names the DID". Both surfaces name the GitHub login, the account number, the DID and which of the two sources proved it, and the two sources are named distinguishably. The localhost read-only viewer of the same store was also read, from a browser-equivalent GET: `openlore ui --port 8791` serves 200 at / ("2 own claims") and at /claims, whose table shows Subject, Predicate, Object, Confidence and CID - "did:plc:ragtjsm2j2vknwkz3zp4oxrd sameAs github:socialacct 1.00 bafyreibqzq..." and the same for github:bioacct - so the viewer names the DID and the GitHub login but NOT the account number and NOT which source proved it; /identity and /identities answer 404 and the navigation offers no identity page. The viewer binds 127.0.0.1 only and renders the operator's own store, so it is not reachable by an outside reader.

```

```text
The published proof itself, captured on the current build (tree 1144ce5) by pointing the PDS endpoint at an examiner-owned loopback receiver, for BOTH proof sources. Social-accounts-proved: POST /xrpc/com.atproto.repo.createRecord with record {"$type":"org.openlore.claim","author":"did:plc:ragtjsm2j2vknwkz3zp4oxrd","subject":"did:plc:ragtjsm2j2vknwkz3zp4oxrd","predicate":"sameAs","object":"github:f1","evidence":["https://github.com/f1","https://api.github.com/user/4242"],"composedAt":"2026-12-01T23:53:48.856475+00:00","confidence":10000,"signature":{"alg":"EdDSA",...}} and rkey bafyreifzm2l6carjqqeodceb3tjfunji5o2ud7vpom3zgbvnqna2sljhly; the CLI printed "Published claim bafyreifzm2l6... at-uri: at://did:plc:ragtjsm2j2vknwkz3zp4oxrd/dev.openlore.claim/abc123". Bio-proved: the identical record shape with object github:f9 and evidence ["https://github.com/f9","https://api.github.com/user/4242"]. The published record states the DID (author and subject), the GitHub account (object plus the profile URL and the account-number URI as evidence) and the time it was composed - the public facts an outside reader needs to repeat the check against both places. It carries no field stating which source proved it: the two records differ in nothing that distinguishes a social-accounts proof from a bio proof, and the evidence list holds no bsky.app link, which is the recorded product decision to keep the proving source off the wire. Separately, with the default configuration the publication step fails ("PDS unreachable: https://placeholder.invalid ...; nothing published. The signed link is kept"), so in the default setup there is no published record for an outside reader at all.

```

```text
Real GitHub account over live endpoints on the current build (openlore 0.2.0 built from tree 1144ce5; no GitHub API base or atproto base override, no GitHub token, no PDS credential, throwaway store in examiner scratch, signed-in DID did:plc:ragtjsm2j2vknwkz3zp4oxrd which is the DID that account's own Bluesky link resolves to). `openlore identity link github pfrazee --yes` -> "github:pfrazee is linked and verified locally, but your repo host could not be reached (PDS unreachable: ... https://placeholder.invalid/...); nothing published. The signed link is kept: retry with `openlore claim publish bafyreifopr2nrrjlunngkdmeayq3wvkjlhdsqzkuw4plvyh2rzv733zfru` once it is reachable". `openlore identity list` -> "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:pfrazee (account 1270099) - verified today; the Bluesky link in the social accounts proved it (record bafyreifopr...)". `openlore identity verify --github pfrazee` -> "github:pfrazee (did:plc:ragtjsm2j2vknwkz3zp4oxrd, account 1270099): verified - the Bluesky link in the social accounts proved it". That account's bio holds no DID anywhere, so only the social-accounts section can have proved it.

```

```text
Bio-only proof (the migration fallback) on the current build: fixture with bio "philosopher. did:plc:ragtjsm2j2vknwkz3zp4oxrd" and social accounts [] verified - "did:plc:ragtjsm2j2vknwkz3zp4oxrd is github:f9 (account 4242) - verified today; the bio names the DID". A bio written the way users write it also verified: markdown bold, the DID inside backticks, a newline, a URL, and a non-breaking space, an em dash and an emoji after it. The fixture request log for both shows ONLY GET /users/<login>; the social-accounts endpoint was never called. `openlore identity verify --github f9` made a second, fresh GET /users/f9 and re-reported "verified - the bio names the DID", so the re-check reads GitHub again instead of trusting stored state.

```
