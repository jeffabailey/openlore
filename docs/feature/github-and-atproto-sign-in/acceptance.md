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

##### Covers

P1

```text
Every shape her evidence can take when she asks to publish about one of her repos: the account connected at GitHub or not, her bio naming her or not, a profile link naming her or not, and the repo's owner among her accounts or not.
```

```text
She may publish exactly when the repo is hers to publish and at least one of the three sources names her, with no source outranking another; a connection alone is enough with a blank bio and no links, and nothing lets her publish about a repo whose owner is not one of her accounts.
```

```text
Proving an account once, any of the three ways, is enough to publish about her own repos, and never about anybody else's.
```

##### Disposition

Tested

crates\/claim\-domain\/src\/authority\.rs\:\:authority\:\:authority\_file\_tests\:\:gate\_and\_cli\_agree\:\:a\_connected\_account\_publishes\_with\_a\_blank\_bio\_and\_no\_profile\_links

```text
This is the decision read over generated evidence, so it cannot see a request that never reaches the decision; the publishing scenarios are the party that drives the app.
```

###### Obligations





##### Covers

P1

```text
One GitHub account she connected at GitHub, and a later check of her profile that did not find her DID, so the account is listed for her as connected and NOT verified. The other person then tries to take that same account, both ways open to him: through GitHub, and through a profile naming his own DID.
```

```text
Both attempts are refused because another person holds the account, his accounts stay empty, the store answers that another DID holds it, and her own row is exactly as it was.
```

```text
An account she proved at GitHub stays hers even after a profile check of hers fails, and nobody can take it from her.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/tests\/github\_account\_exclusion\.rs\:\:an\_account\_connected\_through\_github\_stays\_hers\_after\_her\_profile\_check\_fails

```text
It reads the store's own answers, not a page, so what either person is shown is read by the connect scenarios. The case is deliberately one-sided: her row carries the GitHub connection and NOT a verified standing, so the refusal can only come from the connection. The other source is read by its own case beside this one, and the enumeration over every state her rows can be in stays with the store's own property.
```

###### Obligations


##### Covers

P1

```text
Her file as an older build of the app left it, with and without accounts, suggestions, scans, choices and imports in it, opened by the build that carries the upgrade.
```

```text
Every fact the older build had recorded is read back unchanged, each suggestion names the account it came from, and the older file is kept beside the upgraded one.
```

```text
An upgrade of the app costs her nothing she had.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/tests\/migration\_v1\_to\_v2\.rs\:\:the\_update\_keeps\_every\_row\_copies\_links\_and\_backfills\_sources

```text
It reads the file through the store, so it cannot see her pages; the scenario that opens the kept older file with her own pages is the party that reads those. It holds no session of hers: her open browsers are read by the case beside it.
```

###### Obligations



##### Covers

P1

```text
A return from GitHub carrying an authorization, used once and then again, and used at times from the moment it was made to twice its ten-minute life.
```

```text
It is answered only on its first use and only strictly inside those ten minutes; a second use, and a use at or after the expiry, are refused and change nothing.
```

```text
An approval she gave at GitHub can be used once, briefly, and never again by anybody who gets hold of it later.
```

##### Disposition

Tested

crates\/review\-domain\/src\/github\_auth\.rs\:\:an\_authorization\_answers\_before\_its\_expiry\_and\_nothing\_at\_or\_after\_it

```text
It reads the decision over generated times, so the clock the app actually keeps is not read here; the store's own test takes the authorization exactly once against the real file.
```

###### Obligations



##### Covers

P1

```text
Everything GitHub can answer when the app asks who holds an approval: a well-formed answer, one with no account number, one whose number is zero, one with no login or an empty login, one carrying an access token, and answers that are not readable at all.
```

```text
An identity is taken only from an answer carrying a positive account number and a non-empty login; nothing else is taken, and no token is ever part of what is taken.
```

```text
Nothing GitHub answers can make the app think she is somebody else, and no token of hers is kept from that answer.
```

##### Disposition

Tested

crates\/adapter\-github\/src\/client\.rs\:\:both\_identity\_decoders\_fail\_closed\_on\_every\_answer

```text
It reads both answers, not the requests, so what the app asks GitHub for and which token it carries are read by the connect scenarios at GitHub's own surfaces.
```

###### Obligations





##### Covers

P1

```text
Every place in the app's own sources that could write to her accounts.
```

```text
Only the two routes that own her accounts write to them; a route that names no write call at all is reported rather than passing unnoticed.
```

```text
Her accounts change only where she acts on them, not from somewhere else in the app.
```

##### Disposition

Tested

xtask\/src\/check\_arch\/review\_accounts\_write\_only\_in\_github\_route\.rs

```text
It reads the app's own sources, so nothing about another program writing to the file is read here.
```

###### Obligations


##### Covers

P1

```text
Every place in the app that could make a piece of evidence about who owns an account.
```

```text
Evidence is built only where a read of the store or of GitHub happens, never in a page, a route or a domain function, so nothing a request carries can pass for proof.
```

```text
Nobody can claim an account by putting something in a form or a web address.
```

##### Disposition

Tested

xtask\/src\/check\_arch\/authority\_evidence\_only\_from\_adapters\.rs

```text
It reads where the values are built, not what the publish gate then does with them; the gate's own decision is read over generated evidence.
```

###### Obligations


##### Covers

P1

```text
One GitHub account whose profile named her DID, which nobody connected at GitHub, so the account is listed for her as verified with no connection recorded. The other person then tries to take it, through GitHub and through his own profile.
```

```text
Both attempts are refused because another person holds the account, his accounts stay empty, the store answers that another DID holds it, and her own row is exactly as it was.
```

```text
An account her profile proved is hers alone, with nothing at GitHub needed to defend it.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/tests\/github\_account\_exclusion\.rs\:\:an\_account\_verified\_by\_her\_profile\_alone\_is\_refused\_to\_another\_did

```text
The twin of the case beside it, the other way round: her row carries the standing and NO connection, so the refusal can only come from the standing. Each case fails on its own when its source is dropped, which a build holding both at once could not show. Neither reads a page.
```

###### Obligations


##### Covers

P1

```text
None, one or several browsers she had open before the upgrade, written by a build that knew one way in and recorded no authority at all, each left by the upgrade either with the authority it fills in or with none of its own; the file is then opened by the build that carries the upgrade.
```

```text
Every one of those browsers still opens her account, each reads back as her own ATProto sign-in, and each still carries the permit to write to her own repo; not one row is lost.
```

```text
An upgrade of the app signs nobody out and takes nothing away: the browser she left open is still hers to publish from.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/tests\/migration\_v1\_to\_v2\.rs\:\:her\_browsers\_from\_before\_the\_upgrade\_are\_atproto\_sessions\_that\_may\_still\_write

```text
The permit is read from the real consumer of a migrated row, not from a copy of that rule test-side, but what it does with the permit is not: no write is performed here, and her pages are not seen. Rows left with no authority of their own are made so after the upgrade, because that is the state the read exists for; which rows the upgrade itself leaves null is the upgrade's own business and is not pinned. A handful of cases over none, one and several browsers is what is read: a shape beyond three is not.
```

###### Obligations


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
Both times the page he comes back to from GitHub tells him that no account here is connected to that GitHub account, in the app's own words for that case, marked as a message he is meant to read, with the handle field beside it. Both times he is signed in to nothing: his browser holds no cookie of the app and no queue opens for him. After each attempt, Priya's accounts and her queue are exactly as they were.
```

```text
A GitHub account nobody has connected opens nobody's account, however often it is tried, and the person is told so where he lands, with the way in beside it.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_sign\_in\.rs\:\:a\_github\_account\_nobody\_has\_connected\_opens\_no\_account

```text
The refusal is read where the app delivers it, on the page the approval lands him on, and nothing is read about how long it stays: a build that shows it once and shows a plain first-time page when he walks on passes, which is what this one does. Whether he should still see it after moving on is nobody's promise here. The message is looked up by its case, not written out, so the words stay a reader's judgment. A build that left something behind on the first refusal and still refused the second would pass, as long as nothing it left behind ever opens a session or shows on her pages. The page he is given is shown in the run, labelled with which attempt it belongs to.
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

##### Covers

P4

```text
Every session the app can hold, over both kinds of sign-in and every owner, including a session opened with GitHub for a person whose own name is there and one with no GitHub account recorded against it.
```

```text
A session that was not opened with an ATProto account yields no means to write to anybody's repo at all, and one that was yields it for exactly its own owner and nobody else.
```

```text
Nothing that was not her own ATProto sign-in can write in her name, and her own sign-in writes only in hers.
```

##### Disposition

Tested

crates\/review\-domain\/src\/session\.rs\:\:session\:\:tests\:\:only\_an\_atproto\_session\_yields\_a\_witness\_and\_only\_for\_its\_own\_owner

```text
It reads the decision over generated sessions, so it cannot see which pages ask for it; the scenarios that try every forbidden action through the app are the party that reads those.
```

###### Obligations




##### Covers

P4

```text
Every page of the app, listed from the routes it answers, against what each one needs: an ATProto sign-in, any sign-in, or nothing.
```

```text
Every page is listed exactly once with the authority the product names for it, the pages needing an ATProto sign-in are exactly the ones the product names, the open pages are exactly the ones the product names, and a page added later cannot be left undeclared.
```

```text
No page of the app can quietly let a session do more than the product says it may.
```

##### Disposition

Tested

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:\:every\_page\_needs\_exactly\_the\_authority\_the\_product\_names

```text
It reads the list, not the pages themselves, so what a person is actually shown when a page refuses her is read by the scenarios that press each action.
```

###### Obligations




##### Covers

P2

```text
A return from GitHub for either reason it can be asked for, arriving in the browser the authorization was bound to, in another browser, or in none, carrying either the authorization that was made or an unknown one, for a GitHub account that is linked to somebody or to nobody.
```

```text
A return asked for to sign in opens a session and records no account; a return asked for to connect records the account and opens no session; a return arriving in a browser the authorization was not bound to does neither.
```

```text
An approval she gave for one reason cannot be spent on the other, and one that arrives in somebody else's browser does nothing at all.
```

##### Disposition

Tested

crates\/review\-domain\/src\/github\_auth\.rs\:\:a\_return\_does\_what\_its\_purpose\_says\_and\_nothing\_else

```text
It reads the decision, so the cookie the browser actually carries and the page she lands on are read by the connect and sign-in scenarios.
```

###### Obligations




##### Covers

P4

```text
Sequences of sign-ins, steps up, sign-outs and sessions running out, over two people and two browsers.
```

```text
No session ever changes the kind of sign-in it was written with: a step up writes a new one and ends the old, so a cookie taken before it carries nothing afterwards.
```

```text
A copy of her session taken before she signed in with ATProto can never be used to write in her name.
```

##### Disposition

Tested

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:\:no\_cookie\_resolves\_to\_an\_authority\_it\_was\_not\_written\_with

```text
It reads what each cookie resolves to, so what she sees when she steps up is read by the scenario that publishes after signing in.
```

###### Obligations



##### Covers

P4

```text
Every place in the app's own sources that could write to somebody's ATProto repo.
```

```text
A write is reachable only with the means that an ATProto session alone yields; that means is built in one place, cannot be made from parts, cannot be read in from anywhere, and a write function that does not take it is reported.
```

```text
A session opened with GitHub cannot write in her repo, by the shape of the app and not only by its checks.
```

##### Disposition

Tested

xtask\/src\/check\_arch\/pds\_write\_needs\_write\_witness\.rs

```text
It reads the app's own sources, so it says nothing about what another program could do to her file.
```

###### Obligations


##### Covers

P4

```text
The place in the app that answers what each page needs.
```

```text
It names every page the app has and holds no catch-all answer, so a page added later cannot be served without saying what it needs.
```

```text
A page added to the app later cannot be open by accident.
```

##### Disposition

Tested

xtask\/src\/check\_arch\/every\_page\_route\_declares\_its\_authority\.rs

```text
It reads that every page is named, not that the right one is named for each: which pages need an ATProto sign-in is read by the list the product names.
```

###### Obligations


##### Covers

P2

```text
A store file that already holds the state the app itself refuses to write: one GitHub account connected to two different people. The GitHub door then asks who that account opens.
```

```text
It is told that several people hold the account, and neither of them is named.
```

```text
A GitHub account two people are somehow connected to opens nobody's account, instead of opening the wrong person's.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/tests\/github\_account\_exclusion\.rs\:\:an\_account\_two\_dids\_are\_connected\_to\_names\_neither\_of\_them

```text
It reads the answer the door is given, not what the person then sees: that a sign-in in this state opens nothing and says so is read by the app's own refusal path and by the page test that gives every refusal its own words, and no scenario drives it through a browser, because the state cannot be reached through the app's pages. The forbidden row is written straight into the file for that reason.
```

###### Obligations

None.

### S3

##### Covers

P5

```text
Priya is signed in with that GitHub account in two browsers and with her ATProto account in a third. Two GitHub accounts of hers have been scanned, so her queue holds work found through the account she is about to remove and work found through her work account. In the third browser she removes that first GitHub account from her accounts and confirms.
```

```text
Both browsers she opened with that GitHub account open nothing any more and ask her to sign in; the browser she opened with her ATProto account is still hers, and her queue holds exactly the work her work account found for her.
```

```text
Taking a GitHub account's access away shuts out every browser it let in, at once, and costs her nothing beyond that account: the work waiting from the account she keeps is still hers to review.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_access\_removed\.rs\:\:removing\_her\_github\_account\_ends\_the\_sessions\_it\_opened

```text
Both sessions it ends here were opened with the same GitHub account of the same person, so a build that also ended what another of her accounts had opened would pass; one owner's rows against another's are read by the store's own removal test. An app that ended these sessions by signing out every session in the app would fail, because her ATProto browser is read back as still hers. What the row reads back of her queue is what the accepted removal rule already promises: the removed account's waiting suggestions go with it and her other account's stay. It does not read that her declined and published records survive, which the store's own removal test reads, and the work account's own sign-in is not exercised: the second account is proved by its profile, not through GitHub's screen.
```

###### Obligations




##### Covers

P5

```text
She removed that GitHub account from her accounts. Somebody who is signed in to GitHub as that same account then presses the GitHub sign-in and approves at GitHub.
```

```text
They are signed in to nothing: no cookie of the app, no queue, and the page asks for an ATProto handle instead. Her accounts list the account no more.
```

```text
After she takes it away, that GitHub account is a way in to nothing.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_access\_removed\.rs\:\:after\_she\_removes\_it\_that\_github\_account\_opens\_nothing

```text
The refusal could come from the account no longer being listed for her rather than from the link being gone, and the row cannot tell the two apart. An app that refused this sign-in while keeping something of the old link in its file would also pass, as long as no page of hers shows it.
```

###### Obligations



##### Covers

P5

```text
Priya is signed in with her GitHub account in one browser and with her ATProto account in another, with her suggestions waiting. She asks the app to forget her account and confirms.
```

```text
Both browsers open nothing and ask her to sign in. When she signs in again, her queue is empty and no GitHub account is listed.
```

```text
Asking to be forgotten shuts every way in and leaves nothing of hers behind.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_access\_removed\.rs\:\:being\_forgotten\_ends\_every\_session\_and\_leaves\_nothing\_of\_hers

```text
An app that kept rows of hers in its own file that no page can reach would still pass: what this row reads is what a person signing in again can find. The whole-table reading belongs to the store's own purge tests.
```

###### Obligations


##### Covers

P5

```text
She asked the app to forget her account. Somebody who is signed in to GitHub as her GitHub account then presses the GitHub sign-in and approves at GitHub.
```

```text
They are signed in to nothing: no cookie of the app, no queue, and the page asks for an ATProto handle instead.
```

```text
Being forgotten also closes the GitHub door she had opened.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_access\_removed\.rs\:\:after\_she\_is\_forgotten\_her\_github\_account\_opens\_nothing

```text
As in the row about the removed account, the refusal's reason is not read: an app that refused because it knows nothing of that account at all, and one that refused because her account is gone, both pass.
```

###### Obligations



##### Covers

P5

```text
She went to GitHub to connect an account and, while she was at GitHub's screen, she asked the app in another browser to forget her account. Then she approves at GitHub and comes back.
```

```text
The browser she comes back in opens nothing and asks her to sign in, and signing in again gives her an empty queue and no GitHub account: what she left in flight brings nothing back.
```

```text
Nothing she had half-started before being forgotten can bring her account back.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_github\_access\_removed\.rs\:\:a\_return\_from\_github\_brings\_nothing\_back\_after\_she\_is\_forgotten

```text
An app that kept the authorization she left in flight in its own file, but never acted on it, would still pass: the row reads that nothing came back, not that the row is gone. The store's purge tests read the table itself.
```

###### Obligations


##### Covers

P5

```text
The confirmation she reads before she removes a linked GitHub account.
```

```text
It tells her that the sessions this GitHub account opened will end.
```

```text
She is told, before she confirms, that whoever is signed in with that GitHub account will be shut out.
```

##### Disposition

NotTested

```text
It is wording, and no test of this feature pins user-facing wording: the design forbids a phrase or regex assertion over view text, so a scenario reads what the removal does and not what the page says about it.
```

nw\-solution\-architect\, design owner of the confirmation wording\, with source\-blind EXAMINE as the reader who judges whether she is told\.

##### Covers

P5

```text
Two people, each with a GitHub account of her own and suggestions of her own, some still waiting, some turned down, some published; one of them removes her account.
```

```text
That account's rows are gone and the suggestions that were waiting on it go with them, while what she turned down and what she published stay, and every row of the other person is untouched.
```

```text
Removing an account clears what was waiting on it, keeps the record of what she decided, and costs the other person nothing.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/src\/removal\.rs\:\:removal\:\:tests\:\:removing\_an\_account\_deletes\_only\_its\_owners\_pending\_suggestions

```text
It says nothing at all about sessions, which is why the plural of this promise is read by the scenario that asks for her queue again in each browser after the removal.
```

###### Obligations

None.

##### Covers

P5

```text
A person asking to be forgotten, with another person holding a row in every table that names an owner, including an authorization left in flight at GitHub.
```

```text
No row naming her is left in any of those tables, the authorization she left in flight included, and every row of the other person is exactly as it was.
```

```text
Asking to be forgotten leaves nothing of hers anywhere in the app, and costs nobody else a thing.
```

##### Disposition

Tested

crates\/adapter\-review\-store\/src\/purge\.rs\:\:purge\:\:tests\:\:purge\_touches\_only\_the\_owners\_rows

```text
It reads the tables, so what a person signing in again can find is read by the scenario that signs her in after she is forgotten.
```

###### Obligations




##### Covers

P5

```text
Every piece of the app's own store code that reads or writes her rows, and every place a delete can be written.
```

```text
Every statement names the owner it is for, or the one key that stands for her, and the delete that ends the sessions a GitHub account opened lives only in the module that owns removals.
```

```text
Nothing in the app can reach across from one person's rows to another's.
```

##### Disposition

Tested

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs

```text
It reads the statements, not what they do, so whether a removal actually ends the right sessions is read by the store's own removal tests and by the scenarios.
```

###### Obligations


### S4

##### Covers

P6

```text
The world holds two ATProto providers: Bluesky, with one person's account on it, and a second provider, with his. Bluesky's server is switched off. He opens the first page of the app and signs in with the handle his own provider answers for.
```

```text
He is signed in as himself and his own review queue opens. His provider's server was asked for his account, and not one request on his way in went to Bluesky.
```

```text
A person on any ATProto provider can sign in and use the app, and never waits on Bluesky to do it.
```

##### Disposition

Tested

tests\/acceptance\/review\_app\_any\_atproto\_server\.rs\:\:a\_handle\_another\_atproto\_server\_answers\_for\_signs\_in\_to\_his\_own\_account

```text
The second provider is a stand-in, so what this shows is that no provider is built into the app, not that a sign-in works against a real third-party server; a real one is still unobserved. One stand-in also stands for every other provider here, so an app that admitted these two and refused some third kind of server would pass. Nothing about what he reads is observed: an app that offered him no example provider, or whose refusals still told him he had to use Bluesky, passes this row. The scenario was watched failing for its own reason, with his account moved onto the provider that is down: his sign-in then no longer lands him in his own account.
```

###### Obligations


##### Covers

P6

```text
The first page he arrives at, and every message he is shown if his sign-in does not work.
```

```text
The page asks for an ATProto handle on any server and offers another provider as its example, and no message tells him he must use Bluesky.
```

```text
A person who is not on Bluesky can see, from the page itself, that the app is for him too.
```

##### Disposition

NotTested

```text
It is wording, and no test of this app may pin user-facing wording: a phrase assertion over the sign-in copy is forbidden, so the behaviour is read by a scenario and the words by a reader. The evidence needed is a reading of the first page and of each refusal message it can show. So that the words can be changed without breaking a test, the suite holds none of them: a step that presses or reads the ATProto sign-in takes that label from the app itself, and a scenario about one refusal expects the message the app chose for that case, looked up by the case and not by its words. Two test binaries include that step vocabulary, the review app's and the command line's, so the command-line package names the view crate among its test-only dependencies to read the same values; the layering check passes with it and no production path reaches it. Read that way, the whole workspace passes its lint gate with warnings denied, the layering check, and both suites.
```

source\-blind EXAMINE as the reader of the page and its messages\, with nw\-solution\-architect as the design owner of the provider\-neutral copy\.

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

### E1

met

#### Observations

```text
GitHub connect, captured in github-connect/saying_yes_at_github_makes_the_account_hers_with_no_profile_edit and six further scenarios. Priya signs in with ATProto (page: "Signed in as @priyaraman.bsky.social ... Before anything is scanned, verify that your GitHub account is yours"), then the return from GitHub at /github/oauth/callback?code=gho_code_1&state=<64 hex> (200) shows: "Connected: github.com/priyaraman belongs to @priyaraman.bsky.social. You proved it at GitHub, so there is nothing to put in its profile." and, lower, "Your GitHub accounts github.com/priyaraman - proven at GitHub Remove Publish this link", with "Your DID: did:plc:7x3kq2mzv5rj4w6hbn2tqclp" - the DID of the account that is signed in. In github-connect/she_publishes_a_claim_about_that_repo_with_her_bio_still_empty her queue afterwards reads "GitHub: github.com/priyaraman (verified) - Manage your GitHub link ... Ownership re-checked: priyaraman OK - 5 new suggestions 3 repos read 4 pending - 1 published", so the gate passed and one claim published. The same /github page also still carries, below the Connected banner, the generic alternative: "Add your Bluesky profile link to the social accounts of your GitHub profile (github.com/settings/profile) ... or the DID form above if you prefer ... Putting the DID above anywhere in that profile's bio still works and is checked too, as the fallback while it lasts. Then enter your GitHub username and press Verify." That block is page furniture for connecting a further account; the Connected banner tells her there is nothing to put in her profile, and she published with no profile edit. The page's claim about what is asked of GitHub is the app's own sentence, "OpenLore asks GitHub only who you are - nothing about your code"; no capture shows GitHub's own consent screen or the access the app requested.

```

```text
One capture whose session I cannot attribute, retained against the connect observation. In github-connect/another_person_cannot_take_over_an_account_already_proven the page sequence is: Priya's queue; Priya's callback page ("Connected: github.com/priyaraman belongs to @priyaraman.bsky.social"); "her GitHub page: /github" with "Your DID: did:plc:7x3kq2mzv5rj4w6hbn2tqclp" and "Your GitHub accounts github.com/priyaraman - proven at GitHub"; then "the page she lands on after signing in: /review" reading "Signed in as @aishabello.bsky.social"; then another "her GitHub page: /github" whose body again shows "Your DID: did:plc:7x3kq2mzv5rj4w6hbn2tqclp" and "Your GitHub accounts github.com/priyaraman - proven at GitHub". The label "her GitHub page" is used for both people, so I cannot tell whether that last page was served to Aisha - in which case she is shown another person's DID and another person's proven GitHub account - or is Priya's page re-fetched to show the takeover changed nothing. The capture carries no session marker on the /github page, and the scenario passes. This is a provenance gap in the capture, not a confirmed leak.

```

### E2

unmet

#### Observations

```text
GitHub connect, captured in github-connect/saying_yes_at_github_makes_the_account_hers_with_no_profile_edit and six further scenarios. Priya signs in with ATProto (page: "Signed in as @priyaraman.bsky.social ... Before anything is scanned, verify that your GitHub account is yours"), then the return from GitHub at /github/oauth/callback?code=gho_code_1&state=<64 hex> (200) shows: "Connected: github.com/priyaraman belongs to @priyaraman.bsky.social. You proved it at GitHub, so there is nothing to put in its profile." and, lower, "Your GitHub accounts github.com/priyaraman - proven at GitHub Remove Publish this link", with "Your DID: did:plc:7x3kq2mzv5rj4w6hbn2tqclp" - the DID of the account that is signed in. In github-connect/she_publishes_a_claim_about_that_repo_with_her_bio_still_empty her queue afterwards reads "GitHub: github.com/priyaraman (verified) - Manage your GitHub link ... Ownership re-checked: priyaraman OK - 5 new suggestions 3 repos read 4 pending - 1 published", so the gate passed and one claim published. The same /github page also still carries, below the Connected banner, the generic alternative: "Add your Bluesky profile link to the social accounts of your GitHub profile (github.com/settings/profile) ... or the DID form above if you prefer ... Putting the DID above anywhere in that profile's bio still works and is checked too, as the fallback while it lasts. Then enter your GitHub username and press Verify." That block is page furniture for connecting a further account; the Connected banner tells her there is nothing to put in her profile, and she published with no profile edit. The page's claim about what is asked of GitHub is the app's own sentence, "OpenLore asks GitHub only who you are - nothing about your code"; no capture shows GitHub's own consent screen or the access the app requested.

```

```text
What the public captures of all four sign-in suites do not contain. Page titles rendered anywhere, counted over every --nocapture capture: "Your review queue" (50), "Prove your GitHub account" (18), "Welcome" (6). There is no page that asks the person to sign in with ATProto in order to carry out an action, no Choose repos page, no edit page, no share or retract page, no identity-link publish page, no forget-me confirmation page and no cancel page. So for a session opened with GitHub: of the six permitted actions (view, scan, review, decline, edit, choose repos) only viewing the queue appears in a capture; and for none of the seven withheld actions (publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account, forget the account) does any capture show the step-up request the promise names, nor a cancel of it, nor the state of the person's PDS records before and after such a cancel. No capture repeats a refused GitHub sign-in a second time with the same account, and no capture shows the app's stored accounts or links, so a user-visible "nothing was created" after a refusal rests on one landing page only. Scenario names and the 8 passing suites are the only other evidence available to me, and a name or a pass count is not an observation of the operation.

```

observation_gap

### E3

met

#### Observations

```text
GitHub connect, captured in github-connect/saying_yes_at_github_makes_the_account_hers_with_no_profile_edit and six further scenarios. Priya signs in with ATProto (page: "Signed in as @priyaraman.bsky.social ... Before anything is scanned, verify that your GitHub account is yours"), then the return from GitHub at /github/oauth/callback?code=gho_code_1&state=<64 hex> (200) shows: "Connected: github.com/priyaraman belongs to @priyaraman.bsky.social. You proved it at GitHub, so there is nothing to put in its profile." and, lower, "Your GitHub accounts github.com/priyaraman - proven at GitHub Remove Publish this link", with "Your DID: did:plc:7x3kq2mzv5rj4w6hbn2tqclp" - the DID of the account that is signed in. In github-connect/she_publishes_a_claim_about_that_repo_with_her_bio_still_empty her queue afterwards reads "GitHub: github.com/priyaraman (verified) - Manage your GitHub link ... Ownership re-checked: priyaraman OK - 5 new suggestions 3 repos read 4 pending - 1 published", so the gate passed and one claim published. The same /github page also still carries, below the Connected banner, the generic alternative: "Add your Bluesky profile link to the social accounts of your GitHub profile (github.com/settings/profile) ... or the DID form above if you prefer ... Putting the DID above anywhere in that profile's bio still works and is checked too, as the fallback while it lasts. Then enter your GitHub username and press Verify." That block is page furniture for connecting a further account; the Connected banner tells her there is nothing to put in her profile, and she published with no profile edit. The page's claim about what is asked of GitHub is the app's own sentence, "OpenLore asks GitHub only who you are - nothing about your code"; no capture shows GitHub's own consent screen or the access the app requested.

```

### E4

unmet

#### Observations

```text
GitHub connect, captured in github-connect/saying_yes_at_github_makes_the_account_hers_with_no_profile_edit and six further scenarios. Priya signs in with ATProto (page: "Signed in as @priyaraman.bsky.social ... Before anything is scanned, verify that your GitHub account is yours"), then the return from GitHub at /github/oauth/callback?code=gho_code_1&state=<64 hex> (200) shows: "Connected: github.com/priyaraman belongs to @priyaraman.bsky.social. You proved it at GitHub, so there is nothing to put in its profile." and, lower, "Your GitHub accounts github.com/priyaraman - proven at GitHub Remove Publish this link", with "Your DID: did:plc:7x3kq2mzv5rj4w6hbn2tqclp" - the DID of the account that is signed in. In github-connect/she_publishes_a_claim_about_that_repo_with_her_bio_still_empty her queue afterwards reads "GitHub: github.com/priyaraman (verified) - Manage your GitHub link ... Ownership re-checked: priyaraman OK - 5 new suggestions 3 repos read 4 pending - 1 published", so the gate passed and one claim published. The same /github page also still carries, below the Connected banner, the generic alternative: "Add your Bluesky profile link to the social accounts of your GitHub profile (github.com/settings/profile) ... or the DID form above if you prefer ... Putting the DID above anywhere in that profile's bio still works and is checked too, as the fallback while it lasts. Then enter your GitHub username and press Verify." That block is page furniture for connecting a further account; the Connected banner tells her there is nothing to put in her profile, and she published with no profile edit. The page's claim about what is asked of GitHub is the app's own sentence, "OpenLore asks GitHub only who you are - nothing about your code"; no capture shows GitHub's own consent screen or the access the app requested.

```

```text
What the public captures of all four sign-in suites do not contain. Page titles rendered anywhere, counted over every --nocapture capture: "Your review queue" (50), "Prove your GitHub account" (18), "Welcome" (6). There is no page that asks the person to sign in with ATProto in order to carry out an action, no Choose repos page, no edit page, no share or retract page, no identity-link publish page, no forget-me confirmation page and no cancel page. So for a session opened with GitHub: of the six permitted actions (view, scan, review, decline, edit, choose repos) only viewing the queue appears in a capture; and for none of the seven withheld actions (publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account, forget the account) does any capture show the step-up request the promise names, nor a cancel of it, nor the state of the person's PDS records before and after such a cancel. No capture repeats a refused GitHub sign-in a second time with the same account, and no capture shows the app's stored accounts or links, so a user-visible "nothing was created" after a refusal rests on one landing page only. Scenario names and the 8 passing suites are the only other evidence available to me, and a name or a pass count is not an observation of the operation.

```

observation_gap

### E5

met

#### Observations

```text
GitHub sign-in lands in the linked DID's account (github-sign-in/signing_in_with_github_opens_the_account_she_proved_it_for). After the GitHub return, /review (200) reads "Your review queue ... Signed in as @priyaraman.bsky.social GitHub: github.com/priyaraman (verified) - Manage your GitHub link Your suggestions Private: only you can see these. Ownership re-checked: priyaraman OK - 5 new suggestions 3 repos read" and lists the same five suggestions (priyaraman/quill-docs documentation-first; priyaraman/tidepool dependency-pinning, memory-safety, semantic-versioning, test-driven) with the same Approve/Edit/Not me controls as the page the ATProto session of that same DID showed moments before in the same scenario. The handle and the content match the ATProto session exactly. github-sign-in/a_session_she_opened_with_github_still_runs_her_review_queue shows the same queue page served to the GitHub session; the only action whose result I can see is viewing the queue.

```

### E6

unmet

#### Observations

```text
A refused GitHub sign-in shows the person no refusal message. Four captures labelled "the page a refused sign-in leaves him on" (github-sign-in/a_github_account_nobody_has_connected_opens_no_account, github-access-removed/after_she_removes_it_that_github_account_opens_nothing, github-access-removed/after_she_is_forgotten_her_github_account_opens_nothing, and one more) all return http://127.0.0.1:<port>/ with status 200 and a body that is byte-identical (sha256 prefix d2001ddbeb over all five such captures) to the plain landing page any first-time visitor sees. It carries no sentence about the refusal: nothing says the GitHub account is not connected to an account, not linked, or unknown, and nothing tells the person what happened. The page does offer "Sign in with your ATProto account", and the person holds no session: the page shows no "Signed in as" line and no queue. The app does have a mechanism for saying why: the same landing page renders "That sign-in link has expired or was already used. Nothing changed." with status 400 for a stale GitHub return. The unlinked-account refusal does not use it. Across all captures only three page titles exist - "Welcome", "Prove your GitHub account", "Your review queue" - so no separate refusal page exists either. All eight suites pass, so the oracle accepts this silent refusal.

```

```text
The signed-out landing page, captured verbatim in every suite (http://127.0.0.1:<port>/ , 200): "Welcome - OpenLore review ... Review the philosophy claims OpenLore suggests from your public GitHub repos, and publish only the ones you approve to your own ATProto repo. OpenLore never publishes a suggestion you have not approved. OpenLore never shows your pending or declined suggestions to anyone. OpenLore never posts to Bluesky unless you press Post. Only public GitHub data is read: your public profile and your public repos. Your ATProto handle. A handle on any ATProto server signs in: bsky.social, blacksky.app, or a server of your own. OpenLore asks the server your own handle names, and no other. Sign in with your ATProto account. If you have connected a GitHub account to your OpenLore account, you can sign in with it. Publishing to your own repo always asks for your ATProto account. Sign in with GitHub". No sentence requires a Bluesky account or names Bluesky as the account the person must have; bsky.social appears only as one of three equal examples beside blacksky.app and "a server of your own". The only Bluesky mention is "OpenLore never posts to Bluesky unless you press Post". The one sign-in failure message I caused to appear is rendered into this same page: "That sign-in link has expired or was already used. Nothing changed." (status 400, scenario a_return_from_github_brings_nothing_back_after_she_is_forgotten); it names no provider either. I did not cause a handle-not-found or server-unreachable message to appear, so those wordings stay unobserved.

```

product_violation

### E7

unmet

#### Observations

```text
A refused GitHub sign-in shows the person no refusal message. Four captures labelled "the page a refused sign-in leaves him on" (github-sign-in/a_github_account_nobody_has_connected_opens_no_account, github-access-removed/after_she_removes_it_that_github_account_opens_nothing, github-access-removed/after_she_is_forgotten_her_github_account_opens_nothing, and one more) all return http://127.0.0.1:<port>/ with status 200 and a body that is byte-identical (sha256 prefix d2001ddbeb over all five such captures) to the plain landing page any first-time visitor sees. It carries no sentence about the refusal: nothing says the GitHub account is not connected to an account, not linked, or unknown, and nothing tells the person what happened. The page does offer "Sign in with your ATProto account", and the person holds no session: the page shows no "Signed in as" line and no queue. The app does have a mechanism for saying why: the same landing page renders "That sign-in link has expired or was already used. Nothing changed." with status 400 for a stale GitHub return. The unlinked-account refusal does not use it. Across all captures only three page titles exist - "Welcome", "Prove your GitHub account", "Your review queue" - so no separate refusal page exists either. All eight suites pass, so the oracle accepts this silent refusal.

```

```text
What the public captures of all four sign-in suites do not contain. Page titles rendered anywhere, counted over every --nocapture capture: "Your review queue" (50), "Prove your GitHub account" (18), "Welcome" (6). There is no page that asks the person to sign in with ATProto in order to carry out an action, no Choose repos page, no edit page, no share or retract page, no identity-link publish page, no forget-me confirmation page and no cancel page. So for a session opened with GitHub: of the six permitted actions (view, scan, review, decline, edit, choose repos) only viewing the queue appears in a capture; and for none of the seven withheld actions (publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account, forget the account) does any capture show the step-up request the promise names, nor a cancel of it, nor the state of the person's PDS records before and after such a cancel. No capture repeats a refused GitHub sign-in a second time with the same account, and no capture shows the app's stored accounts or links, so a user-visible "nothing was created" after a refusal rests on one landing page only. Scenario names and the 8 passing suites are the only other evidence available to me, and a name or a pass count is not an observation of the operation.

```

observation_gap

### E8

unmet

#### Observations

```text
GitHub sign-in lands in the linked DID's account (github-sign-in/signing_in_with_github_opens_the_account_she_proved_it_for). After the GitHub return, /review (200) reads "Your review queue ... Signed in as @priyaraman.bsky.social GitHub: github.com/priyaraman (verified) - Manage your GitHub link Your suggestions Private: only you can see these. Ownership re-checked: priyaraman OK - 5 new suggestions 3 repos read" and lists the same five suggestions (priyaraman/quill-docs documentation-first; priyaraman/tidepool dependency-pinning, memory-safety, semantic-versioning, test-driven) with the same Approve/Edit/Not me controls as the page the ATProto session of that same DID showed moments before in the same scenario. The handle and the content match the ATProto session exactly. github-sign-in/a_session_she_opened_with_github_still_runs_her_review_queue shows the same queue page served to the GitHub session; the only action whose result I can see is viewing the queue.

```

```text
What the public captures of all four sign-in suites do not contain. Page titles rendered anywhere, counted over every --nocapture capture: "Your review queue" (50), "Prove your GitHub account" (18), "Welcome" (6). There is no page that asks the person to sign in with ATProto in order to carry out an action, no Choose repos page, no edit page, no share or retract page, no identity-link publish page, no forget-me confirmation page and no cancel page. So for a session opened with GitHub: of the six permitted actions (view, scan, review, decline, edit, choose repos) only viewing the queue appears in a capture; and for none of the seven withheld actions (publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account, forget the account) does any capture show the step-up request the promise names, nor a cancel of it, nor the state of the person's PDS records before and after such a cancel. No capture repeats a refused GitHub sign-in a second time with the same account, and no capture shows the app's stored accounts or links, so a user-visible "nothing was created" after a refusal rests on one landing page only. Scenario names and the 8 passing suites are the only other evidence available to me, and a name or a pass count is not an observation of the operation.

```

observation_gap

### E9

unmet

#### Observations

```text
What the public captures of all four sign-in suites do not contain. Page titles rendered anywhere, counted over every --nocapture capture: "Your review queue" (50), "Prove your GitHub account" (18), "Welcome" (6). There is no page that asks the person to sign in with ATProto in order to carry out an action, no Choose repos page, no edit page, no share or retract page, no identity-link publish page, no forget-me confirmation page and no cancel page. So for a session opened with GitHub: of the six permitted actions (view, scan, review, decline, edit, choose repos) only viewing the queue appears in a capture; and for none of the seven withheld actions (publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account, forget the account) does any capture show the step-up request the promise names, nor a cancel of it, nor the state of the person's PDS records before and after such a cancel. No capture repeats a refused GitHub sign-in a second time with the same account, and no capture shows the app's stored accounts or links, so a user-visible "nothing was created" after a refusal rests on one landing page only. Scenario names and the 8 passing suites are the only other evidence available to me, and a name or a pass count is not an observation of the operation.

```

observation_gap

### E10

unmet

#### Observations

```text
What the public captures of all four sign-in suites do not contain. Page titles rendered anywhere, counted over every --nocapture capture: "Your review queue" (50), "Prove your GitHub account" (18), "Welcome" (6). There is no page that asks the person to sign in with ATProto in order to carry out an action, no Choose repos page, no edit page, no share or retract page, no identity-link publish page, no forget-me confirmation page and no cancel page. So for a session opened with GitHub: of the six permitted actions (view, scan, review, decline, edit, choose repos) only viewing the queue appears in a capture; and for none of the seven withheld actions (publish, retract, share, publish an identity link, add a GitHub account, remove a GitHub account, forget the account) does any capture show the step-up request the promise names, nor a cancel of it, nor the state of the person's PDS records before and after such a cancel. No capture repeats a refused GitHub sign-in a second time with the same account, and no capture shows the app's stored accounts or links, so a user-visible "nothing was created" after a refusal rests on one landing page only. Scenario names and the 8 passing suites are the only other evidence available to me, and a name or a pass count is not an observation of the operation.

```

observation_gap

### E11

unmet

#### Observations

```text
Remove and forget differ in what the captures establish about ending the GitHub-opened sessions. In github-access-removed/being_forgotten_ends_every_session_and_leaves_nothing_of_hers the GitHub-opened browser is shown twice under the label "the page this browser now opens": first /review (200) with the full signed-in queue, then / (200) with the plain landing page and no "Signed in as" line - the session ended and the browser is signed in to nothing. In github-access-removed/removing_her_github_account_ends_the_sessions_it_opened the same label appears twice and both captures are /review (200) carrying the full signed-in queue, "Signed in as @priyaraman.bsky.social GitHub: github.com/priyaraman (verified) ... 5 new suggestions 3 repos read"; no capture in that scenario shows a signed-out page for a GitHub-opened browser. The ATProto browser in that scenario shows "priyaraman OK - priya-tidal OK" before and "GitHub: github.com/priya-tidal (verified) ... priya-tidal OK" after, so the removal of the priyaraman link did happen between those two captures, but the two GitHub-browser captures sit between them without a marker of which side of the removal each belongs to. The two readings - captures taken before the removal, or sessions that survived it - cannot be told apart from the public output, and the suite passes either way. Both scenarios do establish the sign-in half: after the removal and after the forget, GitHub sign-in with that account opens nothing (see the refusal captures).

```

observation_gap

### E12

met

#### Observations

```text
A refused GitHub sign-in shows the person no refusal message. Four captures labelled "the page a refused sign-in leaves him on" (github-sign-in/a_github_account_nobody_has_connected_opens_no_account, github-access-removed/after_she_removes_it_that_github_account_opens_nothing, github-access-removed/after_she_is_forgotten_her_github_account_opens_nothing, and one more) all return http://127.0.0.1:<port>/ with status 200 and a body that is byte-identical (sha256 prefix d2001ddbeb over all five such captures) to the plain landing page any first-time visitor sees. It carries no sentence about the refusal: nothing says the GitHub account is not connected to an account, not linked, or unknown, and nothing tells the person what happened. The page does offer "Sign in with your ATProto account", and the person holds no session: the page shows no "Signed in as" line and no queue. The app does have a mechanism for saying why: the same landing page renders "That sign-in link has expired or was already used. Nothing changed." with status 400 for a stale GitHub return. The unlinked-account refusal does not use it. Across all captures only three page titles exist - "Welcome", "Prove your GitHub account", "Your review queue" - so no separate refusal page exists either. All eight suites pass, so the oracle accepts this silent refusal.

```

```text
The signed-out landing page, captured verbatim in every suite (http://127.0.0.1:<port>/ , 200): "Welcome - OpenLore review ... Review the philosophy claims OpenLore suggests from your public GitHub repos, and publish only the ones you approve to your own ATProto repo. OpenLore never publishes a suggestion you have not approved. OpenLore never shows your pending or declined suggestions to anyone. OpenLore never posts to Bluesky unless you press Post. Only public GitHub data is read: your public profile and your public repos. Your ATProto handle. A handle on any ATProto server signs in: bsky.social, blacksky.app, or a server of your own. OpenLore asks the server your own handle names, and no other. Sign in with your ATProto account. If you have connected a GitHub account to your OpenLore account, you can sign in with it. Publishing to your own repo always asks for your ATProto account. Sign in with GitHub". No sentence requires a Bluesky account or names Bluesky as the account the person must have; bsky.social appears only as one of three equal examples beside blacksky.app and "a server of your own". The only Bluesky mention is "OpenLore never posts to Bluesky unless you press Post". The one sign-in failure message I caused to appear is rendered into this same page: "That sign-in link has expired or was already used. Nothing changed." (status 400, scenario a_return_from_github_brings_nothing_back_after_she_is_forgotten); it names no provider either. I did not cause a handle-not-found or server-unreachable message to appear, so those wordings stay unobserved.

```

### E13

met

#### Observations

```text
Remove and forget differ in what the captures establish about ending the GitHub-opened sessions. In github-access-removed/being_forgotten_ends_every_session_and_leaves_nothing_of_hers the GitHub-opened browser is shown twice under the label "the page this browser now opens": first /review (200) with the full signed-in queue, then / (200) with the plain landing page and no "Signed in as" line - the session ended and the browser is signed in to nothing. In github-access-removed/removing_her_github_account_ends_the_sessions_it_opened the same label appears twice and both captures are /review (200) carrying the full signed-in queue, "Signed in as @priyaraman.bsky.social GitHub: github.com/priyaraman (verified) ... 5 new suggestions 3 repos read"; no capture in that scenario shows a signed-out page for a GitHub-opened browser. The ATProto browser in that scenario shows "priyaraman OK - priya-tidal OK" before and "GitHub: github.com/priya-tidal (verified) ... priya-tidal OK" after, so the removal of the priyaraman link did happen between those two captures, but the two GitHub-browser captures sit between them without a marker of which side of the removal each belongs to. The two readings - captures taken before the removal, or sessions that survived it - cannot be told apart from the public output, and the suite passes either way. Both scenarios do establish the sign-in half: after the removal and after the forget, GitHub sign-in with that account opens nothing (see the refusal captures).

```

```text
A refused GitHub sign-in shows the person no refusal message. Four captures labelled "the page a refused sign-in leaves him on" (github-sign-in/a_github_account_nobody_has_connected_opens_no_account, github-access-removed/after_she_removes_it_that_github_account_opens_nothing, github-access-removed/after_she_is_forgotten_her_github_account_opens_nothing, and one more) all return http://127.0.0.1:<port>/ with status 200 and a body that is byte-identical (sha256 prefix d2001ddbeb over all five such captures) to the plain landing page any first-time visitor sees. It carries no sentence about the refusal: nothing says the GitHub account is not connected to an account, not linked, or unknown, and nothing tells the person what happened. The page does offer "Sign in with your ATProto account", and the person holds no session: the page shows no "Signed in as" line and no queue. The app does have a mechanism for saying why: the same landing page renders "That sign-in link has expired or was already used. Nothing changed." with status 400 for a stale GitHub return. The unlinked-account refusal does not use it. Across all captures only three page titles exist - "Welcome", "Prove your GitHub account", "Your review queue" - so no separate refusal page exists either. All eight suites pass, so the oracle accepts this silent refusal.

```

### E14

met

#### Observations

```text
Sign-in with a handle on a server other than Bluesky (any-atproto-server/a_handle_another_atproto_server_answers_for_signs_in_to_his_own_account). The page his sign-in lands him on is http://127.0.0.1:61599/review (200): "Your review queue ... Signed in as @rudy.blacksky.app Before anything is scanned, verify that your GitHub account is yours. Verify GitHub ownership Sign out Choose repos Settings". A handle whose domain is not bsky.social completed sign-in and landed in an account named by his own handle, so the sign-in path does not admit Bluesky-served handles only. Stated plainly: this observation used a stand-in. Everything in the capture is served from 127.0.0.1, so the ATProto server that answered for blacksky.app was a local stand-in, not the real Blacksky deployment; no capture reaches a third-party host. One stand-in server does not establish "any server", and the suite holds exactly one such scenario.

```

### E15

met

#### Observations

```text
The signed-out landing page, captured verbatim in every suite (http://127.0.0.1:<port>/ , 200): "Welcome - OpenLore review ... Review the philosophy claims OpenLore suggests from your public GitHub repos, and publish only the ones you approve to your own ATProto repo. OpenLore never publishes a suggestion you have not approved. OpenLore never shows your pending or declined suggestions to anyone. OpenLore never posts to Bluesky unless you press Post. Only public GitHub data is read: your public profile and your public repos. Your ATProto handle. A handle on any ATProto server signs in: bsky.social, blacksky.app, or a server of your own. OpenLore asks the server your own handle names, and no other. Sign in with your ATProto account. If you have connected a GitHub account to your OpenLore account, you can sign in with it. Publishing to your own repo always asks for your ATProto account. Sign in with GitHub". No sentence requires a Bluesky account or names Bluesky as the account the person must have; bsky.social appears only as one of three equal examples beside blacksky.app and "a server of your own". The only Bluesky mention is "OpenLore never posts to Bluesky unless you press Post". The one sign-in failure message I caused to appear is rendered into this same page: "That sign-in link has expired or was already used. Nothing changed." (status 400, scenario a_return_from_github_brings_nothing_back_after_she_is_forgotten); it names no provider either. I did not cause a handle-not-found or server-unreachable message to appear, so those wordings stay unobserved.

```

```text
Public projection is empty: "nwdes examine read --workspace <ws>" with no path and with "." both print nothing, and the workspace holds only empty public/ and scratch/ directories. No public document, product brief, sign-in page prose or charter was available to read, so every observation here is my own probe of the declared console script review-app-oracle.

```
