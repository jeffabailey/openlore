# Acceptance brief: github\-and\-atproto\-sign\-in

## Slices

### S1

##### Covers

P1

```text
Signed in with her own ATProto account, and with nothing in her GitHub profile that names her DID - no DID in the bio and no Bluesky link among its social accounts - she asks the app to connect her GitHub account and approves the authorization at GitHub.
```

```text
GitHub asks her only to let OpenLore read her name and public profile, and nothing about her code. GitHub then says who she is for the authorization she approved and for nothing else, exactly once. Her GitHub page lists that account as hers and asks her for no bio edit and no profile link.
```

```text
She proves a GitHub account is hers by saying yes at GitHub, and never edits her GitHub profile to do it.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:saying\_yes\_at\_github\_makes\_the\_account\_hers\_with\_no\_profile\_edit

```text
The app could record the account as hers for any browser that brings back a return from GitHub, instead of only the browser that asked; that nearest wrong behaviour is refused by the two return scenarios, so this one is not tightened for it. The wording of the real github.com screen stays unobserved: what is read back is the access the app asked for.
```

###### Obligations



##### Covers

P1

```text
Having connected that GitHub account at GitHub, with her GitHub bio still naming no DID, she approves a suggestion about one of its repos and confirms publishing it to her own repo.
```

```text
Her repos are read, the claim is written to her own repo, and she is shown the address and the CID of the record that is now there, matching what the preview showed. The suggestion leaves her queue, and nothing acts on her GitHub account again.
```

```text
A claim about her own repo reaches her own repo, proven by the GitHub connection alone, with her GitHub profile untouched.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:she\_publishes\_a\_claim\_about\_that\_repo\_with\_her\_bio\_still\_empty

```text
A gate that counted the connection as proof for every account of that owner, rather than for the account that owns this repo, would still pass here, because she has one account. That the profile sources are still accepted stays covered by the scenarios that already exist for them.
```

###### Obligations


##### Covers

P1

```text
After the connection is made, she approves the very same authorization a second time at GitHub, so GitHub hands her browser a fresh return it would still honour, and she comes back with it.
```

```text
Who she is at GitHub was read only once in the whole visit, her GitHub page says about that account exactly what it said before, and the account is listed once.
```

```text
One approval connects the account once; coming back again with it changes nothing.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:a\_second\_return\_for\_the\_same\_approval\_connects\_nothing\_more

```text
A return kept past ten minutes could still be honoured on its first use; only a second use is observed. The refusal could also come from the browser no longer carrying what it carried the first time rather than from the app remembering that this authorization is spent.
```

###### Obligations


##### Covers

P1

```text
She asks the app to connect her GitHub account, and the authorization waiting at GitHub is approved from a browser that never asked for it.
```

```text
Neither that browser nor hers shows the account as hers.
```

```text
Only the browser that started the connection can finish it, so a return carried elsewhere links nothing.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:a\_return\_from\_github\_in\_a\_browser\_that\_never\_asked\_proves\_nothing

```text
The refusal could be reached because the other browser holds no session at all rather than because it holds no record of this connection; a signed-in second browser is not observed here.
```

###### Obligations


##### Covers

P1

```text
She asks the app to connect her GitHub account and then cancels on GitHub's screen.
```

```text
The account is not shown as hers, her GitHub page still asks her to prove it, and the app never learns who she is at GitHub.
```

```text
Saying no at GitHub leaves everything as it was.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:saying\_no\_at\_github\_connects\_nothing

```text
A cancel that left a pending authorization behind, to be approved later, would still pass; only the refusal at this moment is observed.
```

###### Obligations


##### Covers

P1

```text
She reads the approval screen that github.com itself shows her when the app sends her there.
```

```text
That screen states that OpenLore asks to read who she is, and asks for nothing about her repositories or her code.
```

```text
She can see, on GitHub's own words, that she is giving away nothing but her identity.
```

##### Disposition

NotTested

```text
The screen belongs to github.com. A scenario can read back the access the app asked for, which it does, but not what the real screen states; that needs a real or recorded github.com approval screen.
```

nw\-solution\-architect\, design owner of github\-and\-atproto\-sign\-in \(expectation E2 names the same evidence need\)

##### Covers

P1

```text
After the connection, anything that could ask the app to use her GitHub authorization on her behalf.
```

```text
The app holds no GitHub token anywhere it could be asked for one.
```

```text
Nothing can act on her GitHub account in her name later, because the app kept nothing to act with.
```

##### Disposition

NotTested

```text
An absence inside the app is not visible from outside it. The published scenarios observe the nearest public proxies: the authorization buys one reading of who she is, and no request after the connection carries her authorization.
```

nw\-solution\-architect\, design owner of github\-and\-atproto\-sign\-in \(expectation E4 records the same limit\)

##### Covers

P1

```text
She has a verified GitHub account, a saved choice of repos, a repo she does not own, a finished scan with pending suggestions and one published claim; the app she is using then stops and opens her file again, and after that a second app that never wrote the file opens a copy of it.
```

```text
Her accounts, her choice of repos, the repo she does not own, her pending suggestions and her published claims are exactly what they were, in both readings; she is not asked to sign in again in the session she already held, and that session publishes another claim to her own repo.
```

```text
Nothing of hers is lost when the app that reads her work is not the app that saved it, and she carries on in the session she already had.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_store\_v3\_migration\.rs\:\:everything\_she\_has\_survives\_the\_app\_that\_reads\_her\_file\_next

```text
Both readers here are the build of today, so a loss that only the upgrade step introduces is not observed by this row; the row that opens the file kept from the build before the upgrade observes that. A session that kept its right to publish by being made again, rather than carried over, would also pass.
```

###### Obligations


##### Covers

P1

```text
The file her app saved when it was the build before the upgrade, kept as it was beside the kept first-version file, is opened by the build that carries the upgrade.
```

```text
Her GitHub account and its standing, the repos she chose, the repo she does not own and her pending suggestions are exactly what the row set that file was built from records, and the claim she had already published is counted as published and is not offered to her again.
```

```text
A person who was using the app before the upgrade finds everything she had, with nothing lost and nothing to do again.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_store\_v3\_migration\.rs\:\:her\_file\_from\_the\_build\_before\_the\_upgrade\_is\_read\_whole

```text
The file is opened on a copy, so a build that read the kept file in place and spoiled it would still pass this row. The claims she published live in her own repo and not in that file, so what is read back here is their standing on her queue rather than the records themselves. A build that rebuilt identical rows from scratch, instead of carrying hers over, would also pass.
```

###### Obligations


##### Covers

P1

```text
She has two GitHub accounts: the one she connected at GitHub, and a work account that her bio once proved and whose profile now names her nowhere. She tries to publish a suggestion about a repo of that work account.
```

```text
Nothing is written to her repo, and she is told that it is the work account whose proof is missing.
```

```text
Saying yes at GitHub for one account proves that account only; a repo of an account nothing proves still cannot be published.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:connecting\_one\_account\_does\_not\_prove\_another\_account\_of\_hers

```text
A gate that refused every account other than the connected one, even one whose own bio still proves it, would also pass here; the accounts that keep their profile proof are covered by the scenarios that already exist for them.
```

###### Obligations


##### Covers

P1

```text
After Priya connected her GitHub account, another person signed in to the app with her own account approves a connection at GitHub while GitHub knows her as Priya's GitHub account.
```

```text
The account does not become hers, and what Priya's page says about it is exactly what it said before.
```

```text
An account one person has proven stays that person's alone; nobody else can take it over by saying yes at GitHub.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_connect\.rs\:\:another\_person\_cannot\_take\_over\_an\_account\_already\_proven

```text
The refusal could come from the account being listed already rather than from it belonging to another person; an account proven by that other person's bio alone is not tried here.
```

###### Obligations



##### Covers

P1

```text
A session a person was already holding when the upgrade happened, used in her browser after it.
```

```text
That session is still allowed exactly what it was allowed before, which for a session opened with an ATProto account includes writing to that person's own repo.
```

```text
Nobody who was signed in when the upgrade happened is signed out or finds herself allowed less than before.
```

##### Disposition

NotTested

```text
The kept older file holds such a session, but not the cookie that would let a browser present it, so no browser can take that session up. What one session is allowed also cannot be told apart from what every session is allowed until the second slice gives a session opened at GitHub fewer rights than one opened with an ATProto account.
```

nw\-solution\-architect\, design owner of github\-and\-atproto\-sign\-in for the first public surface that tells one session\'s rights from another \(slice S2\)\, with nw\-functional\-software\-crafter for a kept older file that also carries the browser\'s side of such a session\.

### S2

##### Covers

P2

```text
Priya proved her GitHub account at GitHub while signed in with her ATProto account, and her review queue holds the suggestions of her finished scan. She comes back in a fresh browser, presses the GitHub sign-in the first page offers, and approves at GitHub.
```

```text
She is signed in as her own ATProto handle, the same suggestions are waiting for her, and her GitHub accounts are exactly the ones she had: signing in added none.
```

```text
Her GitHub account gets her into her own account, with everything she had.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_sign\_in\.rs\:\:signing\_in\_with\_github\_opens\_the\_account\_she\_proved\_it\_for

```text
An app that opened her account but wrote the session down as one of the stronger kind would still pass this row; what catches that is the row about writing to her repo. An app that learned who she is with its own GitHub token instead of her approval would also pass here; the connect scenarios observe the one exchange and the one reading.
```

###### Obligations


##### Covers

P3

```text
Priya has proved her GitHub account and her queue is full. Somebody else is at GitHub now: Sam, whose GitHub account no one has connected to any ATProto account. He presses the GitHub sign-in and approves at GitHub, and then presses it and approves again in the same browser.
```

```text
Both times he is signed in to nothing: his browser holds no cookie of the app, no queue opens for him, and the page asks him for an ATProto handle instead. After each attempt, Priya's accounts and her queue are exactly as they were.
```

```text
A GitHub account nobody has connected opens nobody's account, however often it is tried, and takes nothing from the person whose work is already there.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_sign\_in\.rs\:\:a\_github\_account\_nobody\_has\_connected\_opens\_no\_account

```text
A refusal that came from not being able to read who he is at GitHub at all, rather than from no account holding his GitHub account, would also pass: the row reads the refusal, not its reason. A build that left something behind on the first refusal and still refused the second would pass as well, as long as nothing it left behind ever opens a session or shows on her pages; what the second attempt rules out is exactly the half-made record that the next attempt completes.
```

###### Obligations


##### Covers

P4

```text
Priya published one claim with her ATProto account and signed out, then signed in again with GitHub. In that session she tries, one after another, each of the eight ways to write to her own repo or change who the app knows her to be: publishing a claim, retracting one, posting what she published to Bluesky, publishing the link between her accounts, adding a GitHub account from its profile, adding one at GitHub, removing one, and having the app forget her.
```

```text
Each time the app answers with the ATProto sign-in she needs first. Her own repo holds exactly the records it held, her GitHub accounts are unchanged, and the queue she was working on is unchanged and still hers to see.
```

```text
Whoever holds her GitHub account can publish nothing in her name and can take nothing away from her.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_sign\_in\.rs\:\:a\_session\_she\_opened\_with\_github\_writes\_nothing\_to\_her\_own\_repo

```text
An app that answered each of the eight by sending her back to a sign-in page and forgetting what she had asked for would still pass: the row observes that she is asked for the ATProto sign-in and that everything of hers is untouched, not that the app carries her request over. An app that recognised her session as no session at all, rather than as one she opened with GitHub, would also pass this row; the row about signing in with GitHub shows the session is hers.
```

###### Obligations



##### Covers

P4

```text
Signed in with GitHub, Priya asks to publish a pending suggestion and is asked for her ATProto account first. She signs in with it in the same browser and publishes the suggestion.
```

```text
The claim is in her own repo at the address the confirmation names, and her browser carries a different session than the one her GitHub sign-in gave her.
```

```text
Signing in with her ATProto account is all it takes to finish what she started, and it gives her a new session rather than making the old one stronger.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_sign\_in\.rs\:\:she\_signs\_in\_with\_atproto\_and\_the\_claim\_she\_wanted\_is\_published

```text
An app that left the session she got at GitHub alive beside the new one would still pass, because a browser cannot present a session it was never given; the row below records that missing party and its owner.
```

###### Obligations



##### Covers

P4

```text
Signed in with GitHub, Priya turns down one suggestion, opens another to edit it, saves which two repos to scan, and scans again.
```

```text
The suggestion she turned down leaves her queue, the one she edited comes back as the claim it would become, her saved choice is the two repos she picked, and the scan finishes.
```

```text
Everything that costs her repo nothing she can still do with her GitHub account alone.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_sign\_in\.rs\:\:a\_session\_she\_opened\_with\_github\_still\_runs\_her\_review\_queue

```text
An app that showed her the preview while ignoring the confidence she typed would pass this row; what the edit does with her number is observed by the scenarios that publish with an ATProto session. An app that let a GitHub session do one more thing than these would also pass: the row about writing to her repo is the one that names what it may not do.
```

###### Obligations


##### Covers

P4

```text
The session she was holding before she signed in with her ATProto account, presented again afterwards.
```

```text
It opens nothing: the session she had at GitHub is over, so a copy of it taken beforehand is worth nothing after the sign-in.
```

```text
A copy of her GitHub session taken before she signed in with ATProto cannot be used to write in her name afterwards.
```

##### Disposition

NotTested

```text
No public surface hands one browser another browser's session. A scenario can see that her own browser carries a different session afterwards, which it does, but it cannot present the old one again: the browser of this harness only ever sends back what the app gave it, and the browser itself is not an oracle support this role may change.
```

nw\-functional\-software\-crafter for the declared application\-level law over starting a session and stepping up \(crates\/openlore\-review\-app\/src\/routes\/signin\.rs\)\, with nw\-solution\-architect as the design owner if a public surface for it is wanted instead\.

## Expectations

### Rows

#### E1

##### Promises

P1

```text
While signed in with ATProto, a person can start a GitHub connect, approve it at GitHub, and come back to the app which then shows that GitHub account as connected to their own DID.
```

```text
The oracle of P1 sees the connected state the app shows. It does not see whether the link records the same DID that is signed in, nor what the app asked GitHub for.
```

None.

None.

None.

#### E2

##### Promises

P1

```text
The GitHub approval screen the person sees asks only to read their GitHub identity. It does not ask for repository, code, or write access.
```

```text
A user cannot read the scope the app sent; the approval screen belongs to GitHub. An oracle that renders its own page or a stub cannot show what a real GitHub consent screen states.
```

None.

None.

```text
A real GitHub OAuth consent screen, or a recorded capture of it, to observe the requested access.
```

#### E3

##### Promises

P1

```text
After the GitHub account is connected, the publish gate treats the person as having proved GitHub ownership, and the person is never asked to put their DID in their GitHub profile bio.
```

```text
The oracle sees the gate passing. It does not show that the DID-in-bio check was replaced rather than also satisfied by chance, nor what the gate does when the connected account differs from the repo owner.
```

None.

None.

None.

#### E4

##### Promises

P1

```text
The app never acts on the person GitHub account on their behalf after the connect, and any later action that needs GitHub asks them to approve at GitHub again.
```

```text
Keeping no GitHub token is an internal storage fact. From the public surface a user can only see proxies such as a repeated approval prompt; absence of a stored token cannot be observed from outside.
```

no

None.

None.

#### E5

##### Promises

P2

```text
A person whose GitHub account is connected to a DID chooses GitHub sign-in, approves at GitHub, and lands signed in to that same DID account, showing the same handle and the same content as an ATProto session for that DID.
```

```text
The oracle sees the account that is shown after one sign-in. It does not show which DID was matched when a GitHub account has more than one link, nor that no other person data is reachable.
```

None.

None.

None.

#### E6

##### Promises

P3

```text
GitHub sign-in with a GitHub account that has no link to a DID is refused with a message, and the person is sent to ATProto sign-in.
```

```text
The oracle sees the refusal and the pointer to ATProto sign-in. It does not show whether the refusal message tells the person what to do next in terms they can act on.
```

None.

None.

None.

#### E7

##### Promises

P3

```text
After such a refusal nothing has changed: no account was created for that GitHub user, no link exists, no session is open, and a second GitHub sign-in with the same account is refused in the same way.
```

```text
Changes nothing is unbounded from the user point of view. The oracle can only re-check the surfaces it knows about; a change in an unexamined store or in a later path stays invisible.
```

None.

None.

None.

#### E8

##### Promises

P4

```text
In a session opened with GitHub, a person can view, scan, review, decline, edit and choose repos, and each of those actions completes with the same result as in an ATProto session.
```

```text
The oracle may exercise a subset of the six actions. The promise does not define what edit and choose repos cover, so an unchecked variant of either may behave differently.
```

None.

None.

None.

#### E9

##### Promises

P4

```text
In a session opened with GitHub, each of publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account and forget the account asks the person for ATProto sign-in instead of carrying out the action.
```

```text
The oracle may sample some of the seven actions. It also cannot distinguish an action that is hidden or disabled from one that asks for ATProto sign-in, which is what the promise states.
```

None.

None.

None.

#### E10

##### Promises

P4

```text
When one of those actions asks for ATProto sign-in and the person cancels, the PDS record is unchanged, and nothing appears in their PDS until they have completed the ATProto sign-in.
```

```text
Absence of a PDS write is only visible by looking at the PDS from outside the app. An oracle using a stub PDS, or checking only after a successful sign-in, cannot show the cancel path left the PDS untouched.
```

None.

None.

```text
A view of the person PDS records before and after the cancelled action.
```

#### E11

##### Promises

P5

```text
After a linked GitHub account is removed, every session that GitHub account had opened is ended: each of those sessions shows the person as signed out, or asks for sign-in, on its next action.
```

```text
Every session is not observable from one client. An oracle driving a single browser or device cannot show that a session opened elsewhere, or on another device, also ended.
```

None.

yes

None.

#### E12

##### Promises

P5

```text
After a linked GitHub account is removed, GitHub sign-in with that same GitHub account is refused as unlinked and sends the person to ATProto sign-in.
```

```text
The oracle sees one refusal after the removal. It does not show how soon the stop takes effect, nor whether a sign-in started just before the removal still succeeds.
```

None.

yes

None.

#### E13

##### Promises

P5

```text
Forgetting the account has the same two effects as removing a linked GitHub account: the sessions that GitHub account opened end, and later GitHub sign-in with it is refused.
```

```text
A user cannot tell the forget path from the remove path once both end in the same screens, so an oracle that checks only the remove path leaves forget unobserved.
```

None.

yes

None.

#### E14

##### Promises

P6

```text
A person whose handle lives on an ATProto server other than Bluesky, for example Blacksky, completes sign-in and lands in their own account.
```

```text
One server cannot establish any server. An oracle using a local or mock PDS shows that the app does not hard-code one host, not that sign-in works against a real third-party server.
```

None.

None.

```text
A handle on a real non-Bluesky ATProto server, or a clear statement that the observation used a stand-in.
```

#### E15

##### Promises

P6

```text
The sign-in page and every message a person meets while signing in, including its failure messages, state no requirement to use Bluesky and do not name Bluesky as the account they must have.
```

```text
The oracle sees only the messages it causes to appear. Failure messages on untriggered paths, placeholder text, help links and documentation outside the sign-in flow stay unchecked.
```

None.

None.

None.

## Charter

None.

## Examination

None.
