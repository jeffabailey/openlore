# Architecture brief: github\-and\-atproto\-sign\-in

## Paradigm

functional

## Shared records

### Decisions

#### D1

```text
A browser session carries its authority as a value: web_sessions gains authority (atproto or github) and opened_github_user_id, and review_ports::WebSession / NewWebSession (crates/review-ports/src/lib.rs) carry them. review_domain::session owns every pure decision over that value; the app shell only reads the cookie and calls it.
```

#### D2

```text
A GitHub OAuth connection records a proof event: github_accounts gains oauth_proven_at. A recorded authentication this app itself performed is proof of GitHub ownership; a cached verdict about a mutable external field (the bio status column) stays no proof. This distinction amends ADR-089 BR-RRA-2 deliberately rather than carving a general exception.
```

#### D3

```text
The OAuth proof is a third source inside the existing pure decider claim_domain::authority::may_sign, carried by OwnerProofRead::Proof as an oauth field. One function keeps ownership of the publish gate for every caller, so the review app and any later caller cannot diverge on the same world. The alternative, deciding the OAuth case in the route before calling the decider, was rejected for creating a second owner.
```

#### D4

```text
OAuth proof is durable while the link exists: no recency window. Promise P1 states that the connection counts as proof and names no recency condition, and the revocation path a person can use is removing the linked account in the app (P5). A seven-day window was considered and rejected: it would refuse a publish from a person whose bio holds no DID eight days after connecting, which is narrower than P1.
```

#### D5

```text
Writing to the PDS needs a witness value: a PdsWriteWitness with private fields in review-domain, built only from a session that holds ATProto authority, is a required parameter of execute_publish, execute_retract, execute_link and execute_share. A GitHub session cannot build one, so it cannot represent a PDS write. The witness carries the owner DID the write is for, as SigningPermit already carries its signer.
```

#### D6

```text
Every page declares the authority it needs: a total function required_authority(PageRoute) -> AuthorityNeed in crates/openlore-review-app/src/routes/signin.rs matches every PageRoute with no wildcard arm, so a new route cannot compile without declaring whether it needs ATProto authority, any session, or none. The dispatcher asks it once, and a GitHub session asking for an ATProto-only page gets the step-up prompt.
```

#### D7

```text
A GitHub authorization in flight is a row of its own: github_auth_requests, keyed by the hash of the state secret, carrying purpose (signin or connect), owner_did_expected for a connect, and a ten-minute expiry. It is single-use: the row is deleted whatever the return says. The state secret is also set as a __Host-ol_gh_state cookie, so a return spent in another browser is refused. PKCE is not relied on, because this repository holds no evidence that GitHub OAuth app endpoints support it.
```

#### D8

```text
GitHub permission is identity only: the authorization asks for an empty scope. The user access token is used for exactly one GET /user and then dropped; it is never stored, logged or returned to the app layer. The only GitHub credential at rest is the app client secret, read from SECRETS_DIR as the data-key and client-jwk already are.
```

#### D9

```text
One DID per GitHub id across both sources: the add transaction refuses an account another DID holds by EITHER a verified bio status or a non-null oauth_proven_at. Without this, a GitHub id OAuth-linked to one DID could be bio-verified for a second, and GitHub sign-in would have two accounts to open.
```

#### D10

```text
The store moves to schema v3, expand-only, and the version verdict becomes a migration chain: schema_verdict answers with the ordered steps from the recorded version to v3 (v1 then v2, or v2 alone), instead of the single MigrateFromV1 case. Existing web_sessions rows migrate with authority atproto, which is what they are.
```

#### D11

```text
A step-up starts a fresh session: the ATProto return mints a new cookie and a new web_sessions row holding atproto authority, and deletes the GitHub row in the same step. No row ever changes its authority, so a session fixed before the step-up carries no authority after it.
```

#### D12

```text
Removing a linked GitHub account, and forgetting the account, end every web session that GitHub account opened, inside the same transaction that deletes the account rows. The removal transaction gains DELETE FROM web_sessions WHERE owner_did = ? AND opened_github_user_id = ?, and purge gains the new github_auth_requests table by owner_did_expected.
```

#### D13

```text
The GitHub identity exchange is a port beside the other GitHub ports: ports::GithubIdentityOAuthPort (authorize URL, and one code exchange that answers the GitHub numeric id and login), implemented in adapter-github, which already owns the GitHub HTTP client and the GET /user decoding. No new crate and no new transport dependency.
```

#### D14

```text
Sign-in text names no single provider: the landing copy asks for an ATProto handle on any server and names Blacksky as one example. Handle resolution is unchanged: the configured resolver (REVIEW_APP_HANDLE_RESOLVER_URL) already answers for handles on other servers, and replacing it is outside this feature.
```

#### D15

```text
Checker mapping: the authority state machine (which authority a session holds, what each may do, what a removal takes away, state purpose and browser binding, session fixation) is checked with Quint and its Apalache backend, because several actors change the same session and account state over a multi-step protocol. No TLA+ model is added: no claim here depends on fairness or eventual progress. No Agda proof is added: the type-level obligations are the private-field witness and permit types, which Rust visibility already decides.
```

#### D16

```text
A session to start is a sum, not a record with optional halves: NewWebSession becomes Atproto { handle, pds_endpoint } or Github { opened_github_user_id }. Only the ATProto case upserts the accounts row with a freshly resolved handle and PDS endpoint; a GitHub sign-in has neither to offer and must leave the last-seen values alone. The resolved WebSession keeps reading its handle from the joined accounts row, as it already does. This came out of walking a second stressor set: a DID that moved PDS host would otherwise have its endpoint overwritten with nothing by a GitHub sign-in.
```

#### D17

```text
The GitHub sign-in door adds no new abuse class and takes on no new budget. An unauthenticated POST /signin already inserts an in-flight ATProto authorization row, and the GitHub door does the same with the same ten-minute expiry sweep, so the exposure is the one that already exists rather than a new one. Code reading found no per-IP sign-in-start limiter in the review app at all, although ADR-076 section 2 declares one of 20 starts per 10 minutes: that control is declared and not built. Building it is outside this feature and is returned to its owner as a pre-existing gap.
```

#### D18

```text
The authenticated GitHub identity read is GET /user on the existing API base (OPENLORE_GITHUB_API_BASE, default https://api.github.com), never on the OAuth base. The OAuth base seam serves only /login/oauth/authorize and /login/oauth/access_token, because that is where GitHub serves them; /user is an API-base endpoint. Three reasons. The real producer answers /user only on the API base, so a double that answered it on the OAuth seam would make the oracle green against a path production does not serve, and the drift would stay invisible until deploy. adapter-github's client already resolves that base, already carries an Authorization header, and already reshapes a GET /user/{id} body into the account profile (crates/adapter-github/src/client.rs:130 and :333), so the identity read extends an owner instead of adding a second HTTP client. The app's GitHub API base is already wired to FakeGithubAccounts in the acceptance world, so no new seam, config key or server is needed. Consequence: crates/test-support/src/fake_github_accounts.rs joins S1's writable supports and gains an authenticated GET /user arm beside its existing /user/{id} arm; the OAuth double keeps only the authorize URL and the code exchange.
```

#### D19

```text
Across S1 and S2 the GitHub authorization purpose is one closed sum from the start, written and parsed in S1 but only half acted on there: a connect return is spent, a sign-in return is parsed and refused because the sign-in door does not exist yet. That is the intended interim state, not an unfinished branch. S2 is the slice that opens the door and gives the SignIn case its effect; until then the refusal is the correct behaviour for a state no S1 page can produce, and it keeps the callback's match exhaustive with no arm that does both.
```

### Constraints

#### K1

```text
The product authority states no bound on a GitHub numeric id. The design keeps the existing narrower bound as a deviation: an id is a u64 at the port and a BIGINT in the store, and the store refuses an id outside i64 range (crates/adapter-review-store/src/github_accounts.rs to_db_id). GitHub ids are far inside that range today, and a refused id changes nothing.
```

#### K2

```text
At most three GitHub accounts per DID, unchanged (review_domain::repo_scope::MAX_GITHUB_ACCOUNTS). An OAuth connection is admitted by the same limit as a bio verification; there is no separate OAuth allowance.
```

#### K3

```text
A browser session lives 30 days from its start for both authorities, unchanged (ADR-073). The authority a session holds does not change its life.
```

#### K4

```text
A GitHub authorization in flight lives ten minutes and is single-use, matching the existing oauth_auth_requests life. An expired or already-spent state is refused and changes nothing.
```

#### K5

```text
The app keeps no GitHub user token at rest or in memory beyond the one identity read. The only new secret at rest is the GitHub OAuth client secret in SECRETS_DIR; it is never logged and never served.
```

#### K6

```text
No test pins user-facing wording. The provider-neutral sign-in copy is a prose-only change in Rust view strings, verified by review and by source-blind EXAMINE; a regex or phrase assertion over those constants would be a wording pin and is forbidden.
```

#### K7

```text
Budgets are the repository defaults: a unit test median at most 10 ms, a property case about 10 ms, the default suite within 300 s. No infrastructure suite and no derogation is requested: every new sad path is either a pure-core refusal or an in-process HTTP example against the existing hermetic doubles.
```

#### K8

```text
Out of scope and not designed: a GitHub account with no DID, GitHub repo or organization permissions, keeping a GitHub token, sign-in to the local CLI viewer, and the public sameAs proof a federated reader checks. The reader-facing proof stays the bio and profile-link disjunction of ADR-ADR-002.
```

#### K9

```text
The feature declares no new deploy target and no new auto-deploy trigger. It adds two operator inputs, both read at startup by the existing composition root: GITHUB_OAUTH_CLIENT_ID in the environment and a github-oauth-client-secret file in SECRETS_DIR. They are read as a pair, and the property to preserve is that the app never serves a GitHub sign-in door it cannot complete. No client id means this deployment offers no GitHub door: the app serves normally and the secret file, present or not, configures nothing. A client id with no secret refuses startup, naming the file and both remedies. An earlier wording of this constraint said a missing or empty value must refuse; that was one designation of the property mistaken for the property itself, and taken literally it would refuse every deployment and every review-app suite that configures no GitHub application at all. The pair above is the confirmed rule.
```

#### K10

```text
Tests run in the shared Lima VM local-dev unless the host is AP14Q62T6C4043. Every verification command below is the repository-native cargo invocation; the host chooses where it runs.
```

#### K11

```text
Confirmed product decision, carried whole: GitHub sign-in opens the existing account of the one DID the GitHub account is OAuth-linked to; a GitHub session cannot write to the PDS, add or remove identities, or forget the account without ATProto sign-in first (user, 2026-12-05). The design keeps owner_did as the store key, adds no GitHub-only account, and refuses those seven actions both at the route authority table and, for the four PDS writes, by construction.
```

#### K12

```text
Confirmed product decision, carried whole: GitHub OAuth connection is ownership proof for the publish gate in place of the DID-in-bio check; the bio check stays for accounts not connected through OAuth; GitHub permission is identity only (user, 2026-12-05). The design makes the connection a third proof source in the one permit decider, leaves the bio and profile-link sources untouched for accounts connected no other way, asks for an empty OAuth scope and keeps no GitHub user token.
```

#### K13

```text
GitHub sign-in opens the existing account of the one DID the GitHub account is OAuth-linked to; a GitHub session cannot write to the PDS, add or remove identities, or forget the account without ATProto sign-in first (user, 2026-12-05).
```

#### K14

```text
GitHub OAuth connection is ownership proof for the publish gate in place of the DID-in-bio check; the bio check stays for accounts not connected through OAuth; GitHub permission is identity only (user, 2026-12-05).
```

#### K15

```text
The GitHub identity read carries the per-request user access token from the code exchange and nothing else. It must not use, and must not fall back to, the configured GITHUB_TOKEN PAT (AuthMode::Authenticated in crates/adapter-github/src/client.rs). A 401 or an undecodable body is the temporarily-unavailable refusal: no session cookie, no link and no proof are recorded. The support makes this falsifiable: FakeGithubAccounts answers GET /user only for a token its paired OAuth exchange minted, and answers 401 for the app PAT, so an implementation that read /user with the PAT would link the PAT owner's identity and the oracle would fail. The user token is still dropped after that one read, so no GitHub user token is ever at rest.
```

#### K16

```text
A GitHub session row is inserted with authority written explicitly as github, never left to the column default. The default is atproto and an absent value reads as atproto, so a GitHub insert that omitted the column would open a session with the stronger authority and could publish to the PDS. S2's acceptance observes this from outside: after a GitHub sign-in the browser is signed in, and pressing Publish gets the step-up prompt with nothing written to the PDS; an insert that left the column absent would publish instead and fail that scenario.
```

#### K17

```text
Known documentation defect, left unfixed on purpose: ADR-002's revocation sentence cites ADR-094, a number this repository does not hold; it means the session-authority ADR, 003. An accepted ADR body cannot change, so correcting one wrong cross-reference would cost a whole superseding ADR that a reader must then chain through, and nwdes rightly refuses a successor that repeats its predecessor's sections, which this one would. ADR-003 and ADR-004 are superseded for substantive reasons and their own stale numbers are corrected there; this one waits for the next substantive revision of ADR-002 to carry it. The referent is unambiguous and no decision depends on the number.
```

#### K18

```text
The frozen store fixtures are committed with git add -f against the blanket *.duckdb and *.duckdb.wal ignore, which is the repository's existing precedent: tests/fixtures/review-app-store-v1/store/review-app.duckdb and its WAL are force-added with no .gitignore negation. The v2 pair is committed the same way, so .gitignore is no longer a target of this feature; the negation I proposed is subtracted rather than shipped. It would guard a future freeze in this directory, and there is no future freeze to guard: the regenerator refuses unless the build writes schema v2, so once v3 is this build's version the bytes cannot be rewritten by construction. Residue, recorded not fixed: a fixture directory added by some later feature can be silently ignored again, and the control that caught it this time was the oracle reviewer comparing the declared supports against what git holds, not a rule. If that recurs, the negation is the cheap fix and this is its named incident.
```

#### K19

```text
Not a target after all: forgetting the account needs ATProto authority, and that need is one row of the route-authority table in routes/signin.rs, not an edit to this file. The route table being the single place a per-route need is expressed is exactly why; the earlier row was my own duplicate of a decision already made elsewhere.
```

### Reuse

None.

### Impact

None.

### Agreement

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/schema\.rs\:11

Producer

Migrated

```text
The one writer of the schema. v3 is expand-only and a v1 or v2 file is migrated forward once, in one transaction, recording the version last.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/sessions\.rs\:24

Consumer

Migrated

```text
Reads web_sessions; it must select the two new columns and parse the authority totally.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/github\_accounts\.rs\:15

Consumer

Migrated

```text
Reads github_accounts; it must select oauth_proven_at and count it as a claim.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/removal\.rs\:18

Consumer

Migrated

```text
Deletes account rows; it must also delete the sessions the account opened.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/purge\.rs\:15

Consumer

Migrated

```text
Deletes every owner row; it must cover the new table.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/scan\_runs\.rs\:1

Consumer

UnchangedCompatible

```text
Reads scan runs and plans; no column it names changes.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/suggestions\.rs\:1

Consumer

UnchangedCompatible

```text
Reads and writes suggestions; no column it names changes.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/repo\_choices\.rs\:1

Consumer

UnchangedCompatible

```text
Reads and writes repo choices; unchanged.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

crates\/adapter\-review\-store\/src\/secrets\.rs\:1

Consumer

UnchangedCompatible

```text
Reads the sealed ATProto rows; the new GitHub in-flight table is a separate carrier it never touches.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

tests\/acceptance\/review\_app\_repos\_and\_accounts\_fixture\.rs\:1

Consumer

Migrated

```text
The frozen-fixture regenerator: it must also freeze a v2 file, which is the producer side of the migration contract test.
```

the review\-app\.duckdb schema\: persisted data that outlives the build that wrote it

deploy\/README\.md\:387

Consumer

UnchangedCompatible

```text
The operator backup and restore copies the file whole; a restored v2 file migrates forward on the next start.
```

review\_ports\:\:NewWebSession and WebSession\: the session contract between the store adapter and the app

crates\/adapter\-review\-store\/src\/sessions\.rs\:28

Producer

Migrated

```text
Builds WebSession from a row and consumes the NewWebSession sum; both change in this commit.
```

review\_ports\:\:NewWebSession and WebSession\: the session contract between the store adapter and the app

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:252

Consumer

Migrated

```text
Builds the ATProto case at sign-in and at step-up, and reads the authority out of the resolved session.
```

review\_ports\:\:NewWebSession and WebSession\: the session contract between the store adapter and the app

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs\:1

Consumer

Migrated

```text
Builds the GitHub case at GitHub sign-in.
```

claim\_domain\:\:authority\:\:OwnerProofRead\: the evidence contract between the request shell and the publish gate

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:544

Producer

Migrated

```text
The per-request gate builds it from this request reads; it gains the oauth field.
```

claim\_domain\:\:authority\:\:OwnerProofRead\: the evidence contract between the request shell and the publish gate

crates\/claim\-domain\/src\/authority\.rs\:225

Consumer

Migrated

```text
may_sign reads it and decides; the OAuth proof decides first and the two public sources stay a disjunction behind it.
```

claim\_domain\:\:authority\:\:OwnerProofRead\: the evidence contract between the request shell and the publish gate

crates\/openlore\-review\-app\/src\/routes\/share\.rs\:307

Producer

UnchangedCompatible

```text
A test-side producer: it supplies the absent OAuth proof and keeps its assertions.
```

claim\_domain\:\:authority\:\:OwnerProofRead\: the evidence contract between the request shell and the publish gate

crates\/review\-domain\/src\/plans\.rs\:459

Producer

UnchangedCompatible

```text
A test-side producer: same treatment.
```

the review app deployment contract\: environment variables and the files in SECRETS\_DIR

deploy\/README\.md\:387

Producer

Migrated

```text
The operator must supply GITHUB_OAUTH_CLIENT_ID and a github-oauth-client-secret file before the GitHub doors work.
```

the review app deployment contract\: environment variables and the files in SECRETS\_DIR

crates\/openlore\-review\-app\/src\/config\.rs\:247

Consumer

Migrated

```text
Parses the new environment inputs and refuses an invalid base URL as it already does for the API base.
```

the review app deployment contract\: environment variables and the files in SECRETS\_DIR

crates\/openlore\-review\-app\/src\/wiring\.rs\:534

Consumer

Migrated

```text
Reads the new secret file beside data-key and client-jwk and makes the startup probe refuse a missing one.
```

the review app deployment contract\: environment variables and the files in SECRETS\_DIR

tests\/acceptance\/support\/review\_app\/app\.rs\:358

Consumer

Migrated

```text
The acceptance harness supplies both, pointed at the hermetic double.
```

the GitHub OAuth app endpoints\: a third party that changes on its own schedule

crates\/adapter\-github\/src\/lib\.rs\:1

Consumer

UnchangedCompatible

```text
The adapter consumes the documented authorize and token endpoints and GET /user, and fails closed on anything it cannot decode. The real producer cannot be run in a test, so the hermetic double stands in and the drift is a named residual risk.
```

the browser cookie contract\: \_\_Host\-ol\_session and the new \_\_Host\-ol\_gh\_state

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:413

Producer

UnchangedCompatible

```text
The session cookie keeps its name, prefix and flags; only the row behind it gains columns.
```

the browser cookie contract\: \_\_Host\-ol\_session and the new \_\_Host\-ol\_gh\_state

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs\:1

Producer

Migrated

```text
Sets and clears the new host-only state cookie, with the same Secure, HttpOnly and SameSite posture.
```

### Not applicable

None.

### Boundaries

```text
The real openlore-review-app binary served over HTTP at its public origin (hand-rolled hyper, crates/openlore-review-app/src/http.rs), reached as the repository acceptance harness reaches it (tests/acceptance/support/review_app/app.rs). Its page surface is routes::signin::page_route.
```

#### Driven ports

```text
review_ports::SessionPort — browser sessions, now carrying an authority and the GitHub account that opened them
```

```text
review_ports::GithubAccountsRead / GithubAccountsWrite / AccountStatusWrite — the DID GitHub accounts and their proofs
```

```text
review_ports::ScopeRemovalPort and review_ports::ForgetPort — removal and purge, which now also end the sessions an account opened
```

```text
review_ports::SecretStorePort — the sealed in-flight authorization rows
```

```text
ports::GithubIdentityOAuthPort (new) — the GitHub authorize URL and the one identity exchange
```

```text
ports::GithubPort — the public GitHub reads the ownership proof already makes
```

```text
ports::IdentityLookupPort — ATProto handle and DID resolution for any server
```

```text
review_ports::OAuthPort — the ATProto confidential client used by sign-in and by step-up
```

```text
review_ports::UserRepoWritePort / UserRepoReadPort — the owner PDS writes, now reachable only with a PdsWriteWitness
```

```text
Inward only: the app shell (routes, wiring) depends on review-ports and ports, which depend on nothing effectful; review-domain and claim-domain are pure and depend on no adapter; adapters depend on ports and on the pure cores, never on the app or on each other.
```

#### Failures

##### B1

```text
GitHub cannot be reached, answers an error, or the code exchange fails.
```

Refusal

```text
The landing page says signing in with GitHub is temporarily unavailable and nothing changed; the in-flight row is spent, no session exists and no account changed.
```

##### B2

```text
The identity read after a successful exchange carries no positive numeric id or no login.
```

Refusal

```text
The same temporarily-unavailable refusal; the design fails closed exactly as the existing read_account does, and records nothing.
```

##### B3

```text
The arriving state names no live in-flight row (unknown, expired past ten minutes, or already spent).
```

Refusal

```text
The page says that sign-in link has expired or was already used, and nothing changed. Two tabs starting a GitHub authorization in one browser leave only the newer usable, and the older return gets this refusal.
```

##### B4

```text
The arriving return carries no __Host-ol_gh_state cookie, or one that does not match the state.
```

Refusal

```text
The same expired-or-already-used refusal. The in-flight row is left alone, because it is not that browser row to spend.
```

##### B5

```text
The store refuses the write that would record the proof or start the session, after the exchange already happened.
```

Refusal

```text
The temporarily-unavailable refusal; the identity read is dropped, no session cookie is set and no proof is recorded. The person presses again.
```

##### B6

```text
The DID the GitHub account was linked to has been forgotten between the authorization start and its return.
```

Refusal

```text
The sign-in is refused and the person is sent to ATProto sign-in, as for any unlinked account; no account row is re-created.
```

##### B7

```text
The ATProto step-up a GitHub session was sent to does not complete.
```

Refusal

```text
The existing sign-in refusal page; the GitHub session is still live and still cannot write, and nothing was written to the PDS.
```

##### B8

```text
The store cannot be reached when a removal or a forget is asked for.
```

Refusal

```text
The page says the removal did not happen; the account and the sessions it opened are both still there, which is the honest pair. Nothing is reported removed.
```

##### B9

```text
A web_sessions row holds an authority value this build cannot parse.
```

Refusal

```text
That session resolves to nothing and the browser is sent to the landing page; it is never treated as ATProto.
```

##### B10

```text
GITHUB_OAUTH_CLIENT_ID is set and the github-oauth-client-secret file in SECRETS_DIR is missing or empty at startup.
```

Refusal

```text
The existing startup probe refuses before serving, names the secrets file, and gives both remedies: write the application's client secret to that file, or unset GITHUB_OAUTH_CLIENT_ID to serve without the GitHub door. A configured door whose exchange cannot complete is a configuration defect, not something to discover when the first person approves it.
```

##### B11

```text
The configured ATProto handle resolver cannot be reached.
```

Refusal

```text
The existing temporarily-unavailable refusal, for a handle on any server; live sessions keep working. Unchanged by this feature.
```

##### B12

```text
The store file records a schema version this build never wrote.
```

Refusal

```text
The existing startup refusal; the app serves nothing rather than reading rows with a stale understanding of the authority column.
```

### Observations

```text
The page a browser gets for its session cookie: whose account it is (the handle and DID shown), and which actions that page offers or asks to sign in with ATProto for.
```

HTTP reply \(status\, headers\, body\)

```text
Which cookie value or row hash backs the session, when the row was written, and whether a GitHub session was opened minutes or days ago.
```

```text
The GitHub accounts the settings and GitHub pages list for the signed-in DID, each with the standing the page shows: proven by its GitHub connection, proven by its bio, or needing a re-check.
```

HTTP reply \(status\, headers\, body\)

```text
The exact instant a proof was recorded, and the order of two accounts added in the same second.
```

```text
The records in the owner own PDS repo, read back from the PDS after an action.
```

list of records with their at\:\/\/ addresses and CIDs

```text
Which browser session or which authority asked for the write; the record carries no session identity.
```

```text
What the app asks for when a session may not do what was asked: the step-up prompt and the state it says is unchanged.
```

HTTP reply \(status\, headers\, body\)

```text
Whether the refusal was decided by the route authority table or by the absence of a write witness; both refuse before any port call.
```

```text
Whether a later GitHub sign-in with a given GitHub account opens a session at all.
```

HTTP reply \(status\, headers\, body\) and the presence or absence of a session cookie

```text
Why no DID holds the account: never connected, connection removed, or the account forgotten with the rest of the DID.
```

### Equality

the page a browser gets\, the accounts listed\, the PDS records\, and the step\-up prompt

```text
Two app states are equal when no sequence of public requests tells them apart: the same DID is signed in with the same authority, the same accounts are listed with the same standing, the same records are in the PDS, and the same actions are offered. Cookie values, row hashes, timestamps, the order of equal-standing accounts and the in-flight authorization rows are not observable and never part of equality.
```

### Constructors

new\_web\_session

NewWebSession \{ session\_hash\, csrf\_hash\, owner\_did\, handle\, pds\_endpoint\, authority\: SessionAuthority\, opened\_github\_user\_id\: Option\<u64\> \} — built only in routes\:\:signin\, once per sign\-in or step\-up\; authority github requires Some\(opened\_github\_user\_id\) and authority atproto requires None

pds\_write\_witness

review\_domain\:\:session\:\:pds\_write\_witness\(\&WebSession\) \-\> Result\<PdsWriteWitness\, StepUpNeeded\> — the only way to build a PdsWriteWitness\; its fields are private and it has no public constructor\, no Default\, no Clone from raw parts and no serde derive

github\_auth\_request

review\_domain\:\:github\_auth\:\:pending\(purpose\: GithubAuthPurpose\, now\: i64\) \-\> PendingGithubAuth — purpose is SignIn or Connect \{ owner\_did \}\; the value carries the state hash to store\, the cookie value to set and the expiry

oauth\_proof

claim\_domain\:\:authority\:\:OauthProof\:\:of\(owner\_proven\_did\: Option\<\&str\>\) \-\> OauthProof — Proven when the fresh read of the repo owner account row names the signer DID\, Absent otherwise\; built only by adapters and the request shell from a read\, never from a page parameter

session\_authority

review\_domain\:\:session\:\:SessionAuthority\:\:parse\(stored\: \&str\) \-\> Option\<SessionAuthority\> — the store column is read through this total parser\; an unknown value is None and the session does not resolve\, so an unreadable authority is never treated as ATProto

### Laws

#### L1

```text
A session that does not hold ATProto authority yields no write witness, and one that does yields a witness for exactly its own owner DID.
```

Invariant

Domain

review\_domain\:\:session\:\:pds\_write\_witness

##### Treatment

Broad

###### Generator

```text
every WebSession value: authority in {atproto, github}, owner_did over generated DID strings, opened_github_user_id over None and Some(1..=u32::MAX as u64), handle and csrf_hash over generated strings
```

proptest default 256 cases\; DID strings up to 40 bytes

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
a github-authority session whose owner DID is non-empty
```

```text
an atproto-authority session
```

```text
a github-authority session with opened_github_user_id None
```

None.

```text
proptest automatic shrinking on the session record
```

```text
the result is Ok exactly when the generated authority is atproto, and the witness owner equals the generated owner_did; computed from the generated value, not from the function under test
```

```text
a github-authority session for which pds_write_witness returns Ok
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

#### L2

```text
Every page route declares the authority it needs; no route is left undeclared, and only the routes the product names as needing ATProto appear in the ATProto-only set.
```

Invariant

Application

crates\/openlore\-review\-app\/src\/routes\/signin\.rs required\_authority

##### Treatment

Finite

###### Cases

```text
every PageRoute variant, enumerated from a const list the test compares against the match, so a new variant fails the test until it is listed
```

```text
the ATProto-only set is exactly: VerifyGithub, PreviewLink, PublishLink, RemoveAccountConfirm, RemoveAccount, ConfirmPublish, ConfirmPublishSelected, ApproveSelected, ConfirmShare, ConfirmRetract, ConfirmForgetMe, ForgetMePreview, ConnectGithub
```

```text
the public set is exactly: SignIn, PdsReturn, GithubSignIn, GithubCallback, Profile
```

```text
PageRoute is a closed finite enum, so the whole domain is enumerable and a property adds nothing over the exhaustive loop
```

##### Evidence

None.

#### L3

```text
A signing permit is minted exactly when the fresh repo read names a user-owned repo whose current owner is one of the signer listed accounts AND at least one of three sources names the signer DID: that account GitHub OAuth proof, its public bio, or its profile Bluesky link. The three sources are a disjunction with no precedence.
```

Invariant

Domain

claim\_domain\:\:authority\:\:may\_sign

##### Treatment

Broad

###### Generator

```text
RepoRead over Found/Gone/Unfinished with generated owner ids and owner kinds, listed-account sets of 0..=3 ids, OwnerProofRead over Unfinished and Proof with bio in {names signer, names other, blank}, social accounts in {none, DID-form link, handle-form link}, resolutions over Did/NoAccount/Unavailable, and oauth in {Proven, Absent}
```

proptest default 256 cases\; at most 3 listed accounts and at most 4 profile links\, matching the existing link limit

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
oauth Proven with a blank bio and no profile links
```

```text
oauth Absent with a bio naming the signer
```

```text
oauth Absent, blank bio, no links, every source read
```

```text
oauth Proven with a repo whose owner is not listed
```

None.

```text
proptest automatic shrinking over the generated read records
```

```text
the expected verdict is computed from the generated facts by a separate expression in the test (owner listed and user-owned and some source names the signer), never by calling may_sign
```

```text
a permit minted for a repo whose current owner is not a listed account, or a refusal where the OAuth proof names the signer and the repo is still hers
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

#### L4

```text
A GitHub account id is claimed by at most one DID, counting a verified bio status and a recorded OAuth proof alike: the add refuses an account another DID holds by either, and a refusal changes no row.
```

Invariant

Adapter

crates\/adapter\-review\-store\/src\/github\_accounts\.rs admission

##### Treatment

Broad

###### Generator

```text
two DIDs and one GitHub id, over every reachable pair of row states: absent, bio-verified, bio-unverified, oauth-proven, both
```

proptest 32 cases \(the existing budget for this store property\)\, ids in 1\.\.10\_000\_000

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
the id oauth-proven for the first DID and bio-unverified for it, with the second DID adding it
```

```text
the id bio-verified for the first DID with the second DID connecting it through OAuth
```

None.

```text
proptest automatic shrinking over the generated id and row states
```

```text
after the add, the rows of both DIDs are read back and at most one of them holds the id claimed; the expected admission is derived from the generated starting rows
```

```text
both DIDs holding the same id claimed, or a refused add that changed a row
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

#### L5

```text
A spent GitHub return does what its stored purpose says and nothing else: a signin purpose opens a session and records no link, a connect purpose records a link and opens no session, and a return arriving in a browser the state was not bound to does neither.
```

Invariant

Application

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

##### Treatment

Broad

###### Generator

```text
purpose in {SignIn, Connect{did}}, the arriving browser cookie in {the bound value, another value, absent}, the arriving state in {the stored value, an unknown value}, and the account in {OAuth-linked to a DID, unlinked}
```

proptest default 256 cases over the pure decision function

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
a connect purpose with a matching browser cookie
```

```text
a signin purpose with a mismatched browser cookie
```

```text
an unknown state with a matching browser cookie
```

None.

```text
proptest automatic shrinking over the generated return record
```

```text
the expected outcome is read from a table written from the promises in the test, not from the decision function
```

```text
a connect return that opens a session, a signin return that records a link, or either taken on a mismatched browser cookie
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

#### L6

```text
After a linked GitHub account is removed, no live web session names it as the session opener, and the account rows of that DID for that id are gone; the sessions and accounts of every other DID are untouched.
```

Invariant

Adapter

crates\/adapter\-review\-store\/src\/removal\.rs

##### Treatment

Broad

###### Generator

```text
two DIDs, two GitHub ids, and 0..=4 web sessions over every (owner, authority, opener) combination those allow
```

proptest 32 cases \(the existing store property budget\)

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
two sessions opened by the removed account and one opened by the other account
```

```text
an atproto session of the same DID, which survives
```

None.

```text
proptest automatic shrinking over the generated session list
```

```text
the whole web_sessions and github_accounts tables are dumped before and after and compared against the expected row set derived from the generated starting rows
```

```text
a session with the removed opener still resolving, or the other DID losing a row
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

#### L7

```text
Migrating a store file to v3 preserves every fact a v1 or v2 build had recorded, and gives each existing web session the atproto authority it in fact had.
```

RoundTrip

Infrastructure

crates\/adapter\-review\-store\/src\/schema\.rs

##### Treatment

Broad

###### Generator

```text
generated v2 contents: 0..=2 DIDs with 0..=3 accounts each, 0..=4 suggestions, 0..=2 scan runs with plans, 0..=3 web sessions, repo choices and imports
```

proptest 16 cases \(a store open per case\)\; plus the committed frozen v1 fixture as a named example

proptest default RNG with the committed \.proptest\-regressions file as the replay record\; the frozen fixture is the deterministic replay

###### Must include

```text
a store with web sessions and no GitHub accounts
```

```text
the committed frozen v1 fixture
```

None.

```text
proptest automatic shrinking over the generated contents
```

```text
every table is dumped before the migration through the v2 reader and after through the v3 reader, and compared row for row; the authority column is expected atproto for every pre-existing session
```

```text
a row lost or changed by the migration, or a migrated session whose authority is not atproto
```

##### Evidence

None.

#### L8

```text
Forgetting an account leaves no row naming that owner in any owner-bearing table, the new in-flight GitHub authorization table included, and leaves every other owner rows exactly as they were.
```

Invariant

Adapter

crates\/adapter\-review\-store\/src\/purge\.rs

##### Treatment

Finite

###### Cases

```text
the existing whole-table dump over every owner-bearing table, extended with github_auth_requests, asserted empty for the forgotten owner
```

```text
a second owner with a row in every one of those tables, asserted byte-identical after the purge
```

```text
a pending connect authorization of the forgotten owner, asserted gone
```

```text
the population is the fixed list of tables the schema declares, so the test enumerates it; a generator over table names would add nothing and could not name a table the schema does not have
```

##### Evidence

None.

#### L9

```text
No web session row ever changes the authority it was written with: a step-up inserts a new row with a new cookie and deletes the old row, so a cookie taken before the step-up carries no authority after it.
```

Invariant

Application

crates\/openlore\-review\-app\/src\/routes\/signin\.rs start\_session and step\_up

##### Treatment

Broad

###### Generator

```text
sequences of 1..=6 sign-in, step-up, sign-out and expiry events over two DIDs and two browsers
```

proptest default 256 cases\; sequences of at most 6 events

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
a github sign-in followed by a step-up
```

```text
a step-up followed by a reuse of the pre-step-up cookie
```

None.

```text
proptest automatic shrinking over the generated event sequence
```

```text
a model map from cookie to the authority it was first written with is built in the test and compared with what each cookie resolves to after the sequence
```

```text
a cookie that resolves to atproto authority after having resolved to github authority
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

#### L10

```text
A GitHub authorization state is accepted at most once: the second return carrying the same state is refused and changes nothing, and so is a return carrying a state older than ten minutes.
```

Algebraic

Adapter

crates\/adapter\-review\-store\/src\/github\_auth\.rs

##### Treatment

Broad

###### Generator

```text
a stored state with a generated hash and purpose, replayed 1..=3 times, at generated times from the start to twice the ten-minute life
```

proptest default 256 cases over the pure expiry decision plus 16 cases over the real store

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
a second return with the same state inside the life
```

```text
a first return exactly at the expiry second
```

None.

```text
proptest automatic shrinking over the generated times and replay count
```

```text
the expected answer is Some only for the first return strictly inside the life, computed from the generated times in the test
```

```text
a state answered twice, or answered at or after its expiry
```

##### Evidence

None.

#### L11

```text
The GitHub identity exchange answers a positive numeric id and a non-empty login, or an error; it never answers a token and never answers an absent or zero id.
```

Invariant

Adapter

crates\/adapter\-github GithubIdentityOAuthPort

##### Treatment

Broad

###### Generator

```text
GitHub token-endpoint and GET /user bodies: well formed, missing id, id zero or negative, missing login, empty login, extra fields, non-JSON, and an error body
```

proptest default 256 cases over the pure decoder

proptest default RNG with the committed \.proptest\-regressions file as the replay record

###### Must include

```text
a body with a valid login and no id
```

```text
a body with id 0
```

```text
a body carrying an access token field
```

None.

```text
proptest automatic shrinking over the generated body
```

```text
the decoded value is accepted exactly when the generated body carries a positive integer id and a non-empty login; the expectation is derived from the generated body in the test
```

```text
an accepted identity with a non-positive or absent id, or any decoded value carrying a token
```

##### Evidence

None.

### Refuted

```text
A stored proof is never proof, so the OAuth connection must be re-read from GitHub in every request, as the bio is.
```

```text
The law scope was wrong, not the carrier. The rule it comes from guards a cached verdict ABOUT A MUTABLE EXTERNAL FIELD, because the field can change behind the cache. A recorded authentication this app itself performed is a fact about a past event, which nothing outside can change, and no GitHub endpoint will answer a question about it, so there is nothing to re-read.
```

```text
The app holds no GitHub token by product decision, so there is no request that could re-read an OAuth connection at publish time. Keeping the law as stated would make the feature unbuildable rather than safer.
```

```text
A GitHub session can be given the full page set and refused only at the write call, since the write is the thing that matters.
```

```text
The observation set is wider than the PDS. Adding or removing a GitHub account and forgetting the account change the app own state, not the PDS, so a write-site guard alone leaves three of the seven actions promise P4 names unguarded.
```

```text
A GitHub session posting to the remove-account page: no PDS write happens, the write witness is never asked for, and the account is gone.
```

```text
A cumulative set of removed GitHub accounts holding no live session is an invariant of the system.
```

```text
Law scope again: the account can be connected again after the removal, and the new session is legitimate. The property holds for accounts removed AND not connected again since.
```

```text
Quint found it: remove account g of DID d, connect g again from an ATProto session, sign in with GitHub through g. The run violated the first statement at step 4; the restated law verifies.
```

### Claims

#### C1

```text
A PDS write cannot be expressed without ATProto authority: the four write functions take a PdsWriteWitness, whose fields are private to review-domain and which has no public constructor, no Default, no serde derive and no From for raw parts.
```

```text
A GitHub account takeover would publish, retract, share or link in the real person PDS, which is public and permanent.
```

review\_domain\:\:session \(crates\/review\-domain\/src\/session\.rs\)

```text
A review_ports::WebSession resolved from the request cookie by SessionPort::resolve_session.
```

review\_domain\:\:session\:\:pds\_write\_witness\(\&WebSession\) \-\> Result\<PdsWriteWitness\, StepUpNeeded\>

executor\:\:execute\_publish\, execute\_retract\, execute\_link\, execute\_share \(crates\/openlore\-review\-app\/src\/executor\.rs\)

```text
A GitHub session posting to a PDS-writing page gets the step-up prompt and the owner PDS repo holds no new record.
```

```text
Rust visibility is the checker: the claim holds on typed paths inside the workspace. Open bypasses, each left with its runtime check: the store file could be written by another process (the authority column is read through a total parser that refuses an unknown value, so the session does not resolve); a crafter could add a public constructor or a serde derive (an architectural check names the witness type and refuses a Serialize, Deserialize or Default derive on it, as signing_permit_not_serializable already does for the permit); test-only constructors under cfg(test) are exempt by the same rule the permit uses.
```

#### C2

```text
A session authority read from the store is one of exactly two cases, and the read is total over the column's real domain: an absent value is ATProto, the authority every row carried before the column existed, and any present value that is not one of the two recognised ones resolves to no session at all.
```

```text
An unrecognised stored value falling through to the more powerful authority would let a GitHub session write to the PDS. The opposite error costs as much: refusing an absent value would sign out every session that existed before the upgrade, which the migration contract T7 forbids.
```

review\_domain\:\:session\:\:SessionAuthority

```text
The authority column of a web_sessions row, read as an optional string. The column is nullable on every v3 file, fresh or migrated: DuckDB refuses ADD COLUMN with a constraint (Parser Error: Adding columns with constraints not yet supported), and a fresh file is created at v1 and takes the same chain a migrated file takes, so there is one column shape and one reader. No NOT NULL and no CHECK exist in the file; the ALTER carries DEFAULT 'atproto' only.
```

review\_domain\:\:session\:\:SessionAuthority\:\:read\(Option\<\&str\>\) \-\> Option\<SessionAuthority\>\, total over absent and over an unrecognised value

crates\/adapter\-review\-store\/src\/sessions\.rs resolve\_session\, which answers ATProto for an absent value and None for an unrecognised one

```text
A browser whose session row holds an unrecognised authority value is sent to the landing page, signed in to nothing. A browser whose row predates the column stays signed in and keeps ATProto authority, so it can still publish.
```

```text
There is no CHECK constraint to lean on, so the total reader is the only check; the earlier text of this claim named a constraint that cannot exist and is corrected here. An absent value reads as ATProto and grants nothing: DEFAULT 'atproto' records the value for every row already there and for any insert that omits the column, so NULL can only come from a writer that set it explicitly inside the owner's own encrypted store, and that writer could equally have written 'atproto'. The reader must not depend on whether the engine backfills the default, which is the second reason absent reads as ATProto rather than as a refusal. A row written by a newer build is refused by the schema version gate before any read. Rejected alternative: rebuild web_sessions with NOT NULL and a CHECK through create, insert-select, drop and rename. It is not expand-only, it rewrites every existing session row inside the migration transaction, and it would break ADR-088's expand-only rule and T7's read-whole obligation, to add a constraint the reader already enforces.
```

#### C3

```text
A GitHub authorization purpose is a closed sum with the owner DID carried inside the connect case, so a connect return has no way to reach the sign-in effect and a sign-in return has no owner DID to link to.
```

```text
Purpose confusion: a return obtained for one intent spent on the other would either sign an attacker into the victim account or attach the attacker GitHub account to it.
```

review\_domain\:\:github\_auth\:\:GithubAuthPurpose

```text
The purpose and owner_did_expected columns of a github_auth_requests row.
```

review\_domain\:\:github\_auth\:\:purpose\_of\(purpose\: \&str\, owner\_did\_expected\: Option\<\&str\>\) \-\> Option\<GithubAuthPurpose\>

routes\:\:github\_oauth\:\:callback\, which matches the sum and has no arm that does both

```text
A return obtained by pressing Connect does not sign anybody in, and a return obtained by pressing Sign in with GitHub adds no account.
```

```text
A connect row whose owner_did_expected is NULL does not parse and the return is refused; the column is written only by start_connect.
```

#### C4

```text
An OAuth proof value reaching the publish gate is built only from a read of the store in the same request, never from a page parameter.
```

```text
A proof taken from a form field or a query string would let anyone claim ownership of any repo owner account.
```

claim\_domain\:\:authority\:\:OauthProof

```text
The oauth_proven_at column of the repo owner account row, read in this request.
```

claim\_domain\:\:authority\:\:OauthProof\:\:of\(Option\<\&str\>\)

claim\_domain\:\:authority\:\:may\_sign through OwnerProofRead\:\:Proof

```text
A publish from a repo whose owner account the signer has not connected is refused, whatever the request carries.
```

```text
The existing architectural check authority_evidence_only_from_adapters already restricts who builds authority evidence values; the new OauthProof type joins the same list, so only adapters and test support build one.
```

### States

Admitted

```text
A DID with up to three GitHub accounts, each proven by its OAuth connection, by its bio, or by both.
```

None.

Admitted

```text
A DID with a GitHub account whose bio status is unverified while its OAuth proof stands: publishing from that account repos still passes the gate.
```

None.

Admitted

```text
A live GitHub-authority session and a live ATProto-authority session of the same DID at the same time, in different browsers.
```

None.

Admitted

```text
A GitHub account connected through OAuth that holds no DID in its bio at all: the publish gate passes and the public sameAs proof a federated reader checks does not.
```

None.

Admitted

```text
An expired or already-spent GitHub authorization row still in the table until the next expiry sweep; it answers nothing.
```

None.

Excluded

```text
A web session with GitHub authority whose opening GitHub account no DID OAuth-holds. Excluded by the sign-in arm check and by the removal transaction ending the sessions it opened.
```

routes\:\:github\_oauth\:\:callback and crates\/adapter\-review\-store\/src\/removal\.rs

Excluded

```text
A PDS write asked for by a session that does not hold ATProto authority. Excluded by construction: no PdsWriteWitness can be built from such a session.
```

review\_domain\:\:session

Excluded

```text
One GitHub account id claimed by two DIDs, by any mixture of bio and OAuth proof. Excluded inside the add transaction.
```

crates\/adapter\-review\-store\/src\/github\_accounts\.rs

Excluded

```text
A session row that changes its authority. Excluded because start_session is the only writer of the column and a step-up inserts a new row.
```

routes\:\:signin

Excluded

```text
A GitHub account with no DID at all, holding its own account in the app. Excluded by the product decision: owner_did stays the store key and GitHub sign-in opens an existing DID account.
```

product owner

Unknown

```text
Whether the person has revoked the app authorization at GitHub since connecting. The app keeps no token, so it cannot ask. The in-app removal of the account is the revocation path the design offers, and the gap is recorded as a residual risk.
```

product owner

Unknown

```text
Whether GitHub OAuth app endpoints accept a PKCE code challenge. No evidence in this repository decides it, so the design does not rely on PKCE; the state secret is single-use, short-lived and bound to the browser instead.
```

solution architect\, on the next probe of the GitHub OAuth endpoints

Unknown

```text
Whether any deployed store file holds a web_sessions row written by a build older than v2 beyond the committed frozen fixture. The migration chain covers v1 and v2; a version it never wrote is refused rather than read.
```

operator

Admitted

```text
A deployment with no GITHUB_OAUTH_CLIENT_ID: the app serves every existing capability, the GitHub pages show no Connect GitHub affordance and no GitHub sign-in door, and the GitHub identity port is absent rather than failing. This is the posture of every review-app suite that configures no GitHub application, so it is the common case, not an error.
```

None.

### Models

Quint

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

##### Properties

noPdsWriteWithoutAtprotoAuthority

Invariant

```text
Every PDS write in the run was made by a session holding ATProto authority (P4).
```

review\_domain\:\:session\:\:pds\_write\_witness guarding executor\:\:execute\_publish\, execute\_retract\, execute\_link\, execute\_share

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

githubSessionOwnerIsItsLinkedDid

Invariant

```text
A live GitHub-authority session belongs to exactly the DID its opening GitHub account is OAuth-linked to now (P2, P3, P5).
```

routes\:\:github\_oauth\:\:callback sign\-in arm and SessionPort\:\:resolve\_session

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

oneOwnerPerClaimedGithubId

Invariant

```text
No GitHub account id is claimed by two DIDs, counting a verified bio status and a recorded OAuth proof alike.
```

crates\/adapter\-review\-store\/src\/github\_accounts\.rs admission

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

removedAccountHasNoLiveSession

Invariant

```text
A GitHub account a removal or a forget took away, and that has not been connected again since, holds no live session (P5).
```

ScopeRemovalPort\:\:remove\_account and ForgetPort\:\:purge\_owner

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

linksOnlyFromAtprotoAuthority

Invariant

```text
Only a session holding ATProto authority ever creates a proof of a GitHub account, so a GitHub session cannot add a second account for persistence.
```

routes\:\:signin\:\:required\_authority over ConnectGithub and VerifyGithub

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

purposeDecidesTheOutcome

Invariant

```text
A connect return never signs anyone in and a sign-in return never records a link.
```

review\_domain\:\:github\_auth\:\:GithubAuthPurpose

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

noCallbackFromAnotherBrowser

Invariant

```text
No GitHub return is spent in a browser the state was not bound to (login CSRF).
```

the \_\_Host\-ol\_gh\_state cookie check in routes\:\:github\_oauth\:\:callback

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

everyCookieKeepsOneAuthority

Invariant

```text
A session cookie keeps the authority it was minted with; a step-up mints a new one (session fixation).
```

routes\:\:signin\:\:start\_session\, the only writer of web\_sessions\.authority

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

githubSignInIsImpossible

Invariant

```text
Refuted on purpose: its counterexample is the witness that a GitHub sign-in can open a session for the linked DID (P2 is reachable).
```

routes\:\:github\_oauth\:\:callback sign\-in arm

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

publishAfterStepUpIsImpossible

Invariant

```text
Refuted on purpose: its counterexample is the witness that a GitHub session can step up and then publish (the good path of P4 is reachable).
```

routes\:\:signin\:\:pds\_return step\-up arm then executor\:\:execute\_publish

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

oauthProofPublishIsImpossible

Invariant

```text
Refuted on purpose: its counterexample is the witness that a publish passes the ownership gate on the OAuth proof alone, with nothing in the bio (P1 is reachable).
```

claim\_domain\:\:authority\:\:may\_sign with OauthProof\:\:Proven

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

##### Atoms

State

oauthLink

github\_accounts\.oauth\_proven\_at with github\_accounts\.owner\_did

crates\/adapter\-review\-store\/src\/schema\.rs

None.

State

bioVerified

github\_accounts\.status

crates\/adapter\-review\-store\/src\/schema\.rs

None.

State

sessions

web\_sessions rows read as review\_ports\:\:WebSession

crates\/review\-ports\/src\/lib\.rs

None.

State

pending

github\_auth\_requests rows

crates\/adapter\-review\-store\/src\/schema\.rs

None.

State

cookieAuthority

web\_sessions\.authority\, written once at insert

crates\/adapter\-review\-store\/src\/sessions\.rs

None.

Constant

Cookies

model\-only\: the bound on minted session cookies

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

None.

Action

atprotoSignIn

routes\:\:signin\:\:start\_session

crates\/openlore\-review\-app\/src\/routes\/signin\.rs

```text
one store transaction: upsert the account row and insert the session row
```

Action

startConnect

routes\:\:github\_oauth\:\:start\_connect

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

```text
one insert of the in-flight row, then the redirect
```

Action

startSignIn

routes\:\:github\_oauth\:\:start\_sign\_in

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

```text
one insert of the in-flight row, then the redirect
```

Action

connectCallback

routes\:\:github\_oauth\:\:callback connect arm\, calling GithubAccountsWrite\:\:add\_or\_reverify\_oauth

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

```text
the state row is deleted and the account proof written in one transaction
```

Action

githubSignInCallback

routes\:\:github\_oauth\:\:callback sign\-in arm\, calling SessionPort\:\:start\_session

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

```text
the state row is deleted and the session row inserted in one transaction
```

Action

bioVerify

routes\:\:github\:\:verify

crates\/openlore\-review\-app\/src\/routes\/github\.rs

```text
the existing add_or_reverify transaction
```

Action

stepUp

routes\:\:signin\:\:pds\_return step\-up arm

crates\/openlore\-review\-app\/src\/routes\/signin\.rs

```text
the new session row is inserted and the GitHub row deleted in one transaction
```

Action

publish

executor\:\:execute\_publish behind routes\:\:publish\:\:confirm\_publish

crates\/openlore\-review\-app\/src\/executor\.rs

```text
one create in the owner PDS repo, then the read-back
```

Action

removeAccount

ScopeRemovalPort\:\:remove\_account

crates\/adapter\-review\-store\/src\/removal\.rs

```text
account rows, repo choices, pending suggestions and the sessions it opened in one transaction
```

Action

forget

ForgetPort\:\:purge\_owner

crates\/adapter\-review\-store\/src\/purge\.rs

```text
every owner row in one transaction
```

Action

endSession

SessionPort\:\:end\_session and the expiry sweep

crates\/adapter\-review\-store\/src\/expiry\.rs

```text
one delete
```

Action

publishRefused

routes\:\:signin\:\:handle refusing an ATProto\-only route to a GitHub session

crates\/openlore\-review\-app\/src\/routes\/signin\.rs

```text
no port call at all
```

Action

callbackFromAnotherBrowser

routes\:\:github\_oauth\:\:callback\, the browser\-cookie mismatch arm

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

```text
no write
```

##### Assumptions

```text
Two DIDs, two GitHub accounts, two session slots, two browsers and five cookies; the stopping bound is eight steps under the Apalache backend.
```

```text
One GitHub authorization is in flight at a time; a second start is not modelled.
```

```text
Each step is atomic: a store transaction either happens whole or not at all. Partial transactions, crashes inside one and concurrent writers are not modelled.
```

```text
Session expiry is a nondeterministic end, never a duration; no wall-clock time, no latency and no throughput is modelled.
```

```text
HTTP, cookie bytes, hashing, the handle and URL parsers, GitHub own token endpoint and page wording are outside the model.
```

##### Mutants

###### N1

```text
publish admits any live session instead of only an ATProto-authority one.
```

###### Kills

noPdsWriteWithoutAtprotoAuthority

###### N2

```text
the sign-in return drops the check that the GitHub account is OAuth-linked and signs the person into an account anyway.
```

###### Kills

githubSessionOwnerIsItsLinkedDid

###### N3

```text
the bio verification drops the one-owner check, so a GitHub id another DID holds can be verified again.
```

###### Kills

oneOwnerPerClaimedGithubId

###### N4

```text
removing an account leaves the sessions it opened alone.
```

###### Kills

removedAccountHasNoLiveSession

###### N5

```text
a connect may be started from any live session, not only from one holding ATProto authority.
```

###### Kills

linksOnlyFromAtprotoAuthority

###### N6

```text
the sign-in return accepts a state stored for a connect, ignoring its purpose.
```

###### Kills

purposeDecidesTheOutcome

###### N7

```text
the sign-in return drops the browser binding and accepts a state from any browser.
```

###### Kills

noCallbackFromAnotherBrowser

###### N8

```text
the step-up changes the GitHub session authority in place instead of minting a new cookie.
```

###### Kills

everyCookieKeepsOneAuthority

### Closure

```text
A GitHub OAuth connection proves GitHub ownership for the publish gate (P1)
```

Safety

Pass

DesignedNotBuilt

```text
The claimable-by check excludes a GitHub id claimed by two DIDs, and the gate mints a permit only from a fresh repo read plus a source naming the signer. Quint invariants oneOwnerPerClaimedGithubId and noPdsWriteWithoutAtprotoAuthority verified with the Apalache backend at eight steps.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A GitHub OAuth connection proves GitHub ownership for the publish gate (P1)
```

Inhabitation

Pass

DesignedNotBuilt

```text
A publish passing the gate on the OAuth proof with a blank bio is reachable: the Quint witness oauthProofPublishIsImpossible is refuted by a counterexample run.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A GitHub OAuth connection proves GitHub ownership for the publish gate (P1)
```

PublicReachability

Pass

DesignedNotBuilt

```text
The chain is an ATProto sign-in, a press of Connect GitHub, the GitHub return, then a publish of a suggestion from that account repo, all through the real binary HTTP surface; the observation is the record read back from the owner PDS.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A GitHub OAuth connection proves GitHub ownership for the publish gate (P1)
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: every transition is one synchronous HTTP request in one process, and no promise here depends on eventual scheduling or on fairness.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
GitHub sign-in opens the linked DID account, and an unlinked account is refused (P2, P3)
```

Safety

Pass

DesignedNotBuilt

```text
A GitHub-authority session exists only for the DID the opening account is OAuth-linked to; the purpose and browser bindings refuse a return obtained for another intent or in another browser. Quint invariants githubSessionOwnerIsItsLinkedDid, purposeDecidesTheOutcome and noCallbackFromAnotherBrowser verified at eight steps.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
GitHub sign-in opens the linked DID account, and an unlinked account is refused (P2, P3)
```

Inhabitation

Pass

DesignedNotBuilt

```text
The Quint witness githubSignInIsImpossible is refuted by a counterexample run: a GitHub sign-in opens a session for the linked DID.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
GitHub sign-in opens the linked DID account, and an unlinked account is refused (P2, P3)
```

PublicReachability

Pass

DesignedNotBuilt

```text
POST /signin/github then GET /github/oauth/callback on the real binary, observed as the queue page of that DID with its handle, and as the refusal page plus no cookie for an unlinked account.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
GitHub sign-in opens the linked DID account, and an unlinked account is refused (P2, P3)
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: the sign-in is one synchronous request-response pair; nothing is promised to happen eventually.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A session opened with GitHub cannot write to the PDS or change identities (P4)
```

Safety

Pass

DesignedNotBuilt

```text
Two layers: the exhaustive route-authority table refuses the page, and no PdsWriteWitness can be built from a GitHub session, so the write call cannot be expressed. Quint invariants noPdsWriteWithoutAtprotoAuthority, linksOnlyFromAtprotoAuthority and everyCookieKeepsOneAuthority verified at eight steps.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A session opened with GitHub cannot write to the PDS or change identities (P4)
```

Inhabitation

Pass

DesignedNotBuilt

```text
The good path is reachable: the Quint witness publishAfterStepUpIsImpossible is refuted, so a GitHub session can step up and then publish.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A session opened with GitHub cannot write to the PDS or change identities (P4)
```

PublicReachability

Pass

DesignedNotBuilt

```text
A GitHub session posting to each of the seven named pages on the real binary, observed as the step-up prompt and as an unchanged PDS repo and unchanged account list.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A session opened with GitHub cannot write to the PDS or change identities (P4)
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: a refusal is immediate and synchronous.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
Removing a linked GitHub account, or forgetting the account, takes its access away (P5)
```

Safety

Pass

DesignedNotBuilt

```text
The removal transaction deletes the account rows and the sessions that account opened together, and a later GitHub sign-in finds no link. Quint invariant removedAccountHasNoLiveSession verified at eight steps, after its first statement was refuted and restated.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
Removing a linked GitHub account, or forgetting the account, takes its access away (P5)
```

Inhabitation

Pass

DesignedNotBuilt

```text
The reachable end state is the one the removal leaves: the Quint run reaches a removal with no live session for the account and the account connectable again afterwards.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
Removing a linked GitHub account, or forgetting the account, takes its access away (P5)
```

PublicReachability

Pass

DesignedNotBuilt

```text
Remove the account from an ATProto session on the real binary, then replay the GitHub session cookie and start a GitHub sign-in: observed as the landing page for the old cookie and a refusal for the sign-in.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
Removing a linked GitHub account, or forgetting the account, takes its access away (P5)
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: the removal is one transaction and takes effect within it; nothing is deferred.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A person with a handle on any ATProto server can sign in (P6)
```

Safety

Pass

DesignedNotBuilt

```text
The sign-in pin is unchanged: a sign-in completes only when the token subject is byte-equal to the DID the handle resolved to, whatever server served it. No new state and no new refusal.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A person with a handle on any ATProto server can sign in (P6)
```

Inhabitation

Pass

DesignedNotBuilt

```text
The existing sign-in path already admits a handle on another host: the ATProto double can serve extra hosts (FakeAtprotoNetwork::start_with_extra_hosts), and the broad-permission fallback of ADR-073 covers a server offering no granular scopes.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A person with a handle on any ATProto server can sign in (P6)
```

PublicReachability

Pass

DesignedNotBuilt

```text
POST /signin with a handle on a second ATProto host on the real binary, observed as that DID queue page.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

```text
A person with a handle on any ATProto server can sign in (P6)
```

Liveness

Pass

DesignedNotBuilt

```text
No liveness claim: one synchronous sign-in exchange.
```

##### Evidence

docs\/architecture\/models\/github\_sign\_in\_authority\.qnt

### Risks

#### Y1

Stressor

```text
Negates: GitHub answers. A GitHub OAuth outage, or GitHub refusing the app.
```

```text
ATProto sign-in, every read, and publishing from an account whose bio proves it.
```

```text
No GitHub sign-in and no new connection; publishing from an OAuth-only account keeps working, because the proof is already recorded and needs no GitHub call.
```

```text
A session opened without a completed exchange, and a publish passing on an account nobody proved.
```

```text
The ATProto door and every proof already recorded.
```

solution architect

#### Y2

Stressor

```text
Negates: the person controls their GitHub account. The GitHub account is taken over.
```

```text
The PDS: nothing is published, retracted, shared or linked, no account is added or removed and the account cannot be forgotten.
```

```text
The attacker reads the private queue and can decline or edit pending suggestions and change repo choices, because promise P4 grants a GitHub session exactly those actions.
```

```text
Any PDS write, any change to the GitHub account list, and forgetting the account.
```

```text
ATProto authority, which the attacker does not hold; and the real person removing the GitHub account, which ends the attacker sessions at once.
```

product owner — P4 accepts the read and decline exposure\; this names it so the acceptance can be deliberate

#### Y3

Stressor

```text
Negates: a store transaction is atomic. The process stops between the GitHub exchange and the write that records its result.
```

```text
Nothing half-written: no proof and no session, because the state row and the result are written in one transaction.
```

```text
The person presses again; the spent state is gone so the authorization is started afresh.
```

```text
A recorded proof with no spent state, or a spent state with a half-written proof.
```

```text
The single-use in-flight row.
```

solution architect

#### Y4

Stressor

```text
Negates: only this app writes the store file. Another process, or a newer build, writes a web_sessions authority this build does not know.
```

```text
Fail closed: the row does not parse, the session resolves to nothing.
```

```text
The person is signed out and signs in again.
```

```text
An unknown authority value read as ATProto.
```

```text
The total parser and the schema version gate.
```

solution architect

#### Y5

Stressor

```text
Negates: GitHub never reuses a numeric user id.
```

```text
Nothing in the design detects it; the proof names the id.
```

```text
Nothing: a reused id would open the first person DID account for a second person.
```

```text
Nothing is forbidden by construction here, which is why it is recorded.
```

```text
Removing the account in the app. The design rests on GitHub not reusing user ids, which this repository holds no evidence for either way.
```

product owner — accept\, or ask for a periodic re\-check of the connected login against the stored id

#### Y6

Stressor

```text
Negates: a removal takes effect before the next request. A removal lands while a request of a session that account opened is already in flight.
```

```text
No write: the in-flight request can finish at most one read-only or local action, and any PDS write needs a witness its session cannot build.
```

```text
One page rendered, or one decline or edit, after the removal.
```

```text
A PDS write, or a second request after the removal.
```

```text
The session row is gone, so the next request resolves nothing.
```

solution architect

#### Y7

Stressor

```text
Negates: the operator supplies the GitHub client secret. It is missing, empty or rotated mid-flight.
```

```text
Everything that does not need GitHub OAuth.
```

```text
The startup probe refuses a missing secret; a rotation mid-flight fails the exchange and spends the state.
```

```text
A GitHub sign-in door offered by an app that cannot complete it.
```

```text
The existing probe and the existing refusal page.
```

platform operator

#### Y8

SinglePointOfFailure

```text
One configured ATProto handle resolver (REVIEW_APP_HANDLE_RESOLVER_URL, bsky.social by default) answers for every provider handle.
```

```text
Live sessions and every read.
```

```text
No new sign-in at all while it is down, for Bluesky and Blacksky handles alike.
```

```text
Completing a sign-in for a handle nobody resolved.
```

```text
Nothing: this is the obligation this feature does not take on. Replacing resolution is out of scope and goes to the backlog, named here so promise P6 is not read as independence from Bluesky infrastructure.
```

product owner — backlog\: resolve a handle at its own server

#### Y9

SinglePointOfFailure

```text
github.com itself: a GitHub sign-in has no second door.
```

```text
ATProto sign-in, which every account already has.
```

```text
GitHub sign-in refused while GitHub is down.
```

```text
Offering a GitHub button that silently fails.
```

```text
The ATProto door, and the refusal page that names it.
```

solution architect

#### Y10

Bypass

```text
A crafter adds a Serialize, Deserialize, Default, Clone-from-parts or public constructor to PdsWriteWitness, or builds one outside review_domain::session.
```

```text
Nothing: the construction claim would be void.
```

```text
Nothing.
```

```text
Any public path to a witness other than the one constructor.
```

```text
An architectural check over the type name and its derives, built like the existing signing_permit_not_serializable rule; cfg(test) construction stays exempt as it already is for the permit.
```

crafter\, enforced by cargo xtask check\-arch

#### Y11

Bypass

```text
The operator admin listener forgets a person without any session at all.
```

```text
By design: the operator forget is an operator power, not a session power.
```

```text
A forget with no session authority.
```

```text
The admin listener reaching any address other than loopback.
```

```text
The existing loopback-only check on ADMIN_LISTEN_ADDR.
```

platform operator

#### Y12

Bypass

```text
The person revokes the app authorization at GitHub. The app keeps no token, so it never learns.
```

```text
Nothing changes in the app; the recorded proof stays.
```

```text
The proof outlives the GitHub-side revocation.
```

```text
Nothing is forbidden by construction, which is why it is recorded.
```

```text
Removing the linked account in the app, which is the revocation path the design offers and promise P5 covers. A seven-day proof window would bound this and was rejected for narrowing promise P1.
```

product owner — accept\, or ask for the proof window

#### Y13

Stressor

```text
Negates: a sign-in door is rate limited. A flood of unauthenticated sign-in starts, GitHub or ATProto.
```

```text
Every signed-in session; each in-flight row is small and expires in ten minutes.
```

```text
The in-flight table grows for up to ten minutes and the store does more work.
```

```text
A session or a link created without a completed exchange.
```

```text
The ten-minute expiry sweep and the single-use state. ADR-076 section 2 declares a per-IP budget of 20 sign-in starts per 10 minutes; code reading found no per-IP limiter in the review app, so that control is declared and not built. This feature doubles the number of doors behind the same missing control and does not build it.
```

solution architect and platform operator — pre\-existing gap\, named here\, not fixed here

#### Y14

Stressor

```text
Assumption negated: that reading the OAuth proof first also saves the read it replaces. It does not. The proof order short-circuits the publish DECISION, not the scan's reads, so an account proven by OAuth still costs the scan one social-accounts request per scan against the GitHub rate budget, exactly as a bio-only account does.
```

```text
Correctness and the ownership-re-checked-before-every-scrape invariant: every proof source the gate may read is still read in the request that decides, so no verdict is served from a stale read.
```

```text
The wasted request. On a rate-limited budget it brings a large owner's scan closer to the limit, and the degraded outcome is the existing rate-limit refusal, which already has its own page and retry.
```

```text
Skipping a proof read merely because another source already answered, if that turns the per-scan ownership re-check into a conditional one or makes the number of reads depend on a value the request has not yet validated. Any such short-circuit must keep the re-check observable per account and per scan.
```

```text
Open with the solution architect, raised by the crafter after S1: whether the scan should skip the social-accounts read for an account whose OAuth proof already answers. It is a rate-budget question, not a correctness one, so it is deliberately not in S2's scope; it needs the existing social_accounts_reads_of observation to stay a per-scan count before any such subtraction lands.
```

solution architect

### Architectural tests

#### T1

```text
A PDS write is reachable only with a write witness: in the review app sources, UserRepoWritePort, create_claim_record and create_post_record are named only by crates/openlore-review-app/src/executor.rs and the composition root; every write function in executor.rs takes a PdsWriteWitness parameter; PdsWriteWitness is built outside cfg(test) only in crates/review-domain/src/session.rs; and the type carries no Serialize, Deserialize, Default or public field. The rule reports an executor write function that does not take the witness, so it cannot pass vacuously.
```

xtask\/src\/check\_arch\/pds\_write\_needs\_write\_witness\.rs

```text
cargo xtask check-arch
```

#### T2

```text
Every page declares the authority it needs: the match in crates/openlore-review-app/src/routes/signin.rs that answers required_authority names every PageRoute variant and holds no wildcard arm, so a route added later cannot compile without a declared authority. The rule parses the file and compares the match arms with the enum variants.
```

xtask\/src\/check\_arch\/every\_page\_route\_declares\_its\_authority\.rs

```text
cargo xtask check-arch
```

#### T3

```text
The accounts write port stays in the two routes that own it: the existing review_accounts_write_only_in_github_route rule extends its allowed set to crates/openlore-review-app/src/routes/github_oauth.rs, and keeps reporting a route that names no write call so it cannot pass vacuously.
```

xtask\/src\/check\_arch\/review\_accounts\_write\_only\_in\_github\_route\.rs

```text
cargo xtask check-arch
```

#### T4

```text
Store SQL stays owner-scoped and DELETE stays in its modules: the existing review_store_owner_scoped_sql rule covers the new table, so github_auth_requests SQL names its state key or owner_did_expected, and the new DELETE on web_sessions by owner and opener lives in the removal module.
```

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs

```text
cargo xtask check-arch
```

#### T5

```text
Authority evidence is built only by adapters: the existing authority_evidence_only_from_adapters rule covers the new OauthProof value, so no page, route or domain function builds one outside an adapter or test support.
```

xtask\/src\/check\_arch\/authority\_evidence\_only\_from\_adapters\.rs

```text
cargo xtask check-arch
```

### Contract tests

None.

## Slices

### S1

#### Targets

crates\/claim\-domain\/src\/authority\.rs

Extend

```text
OwnerProofRead::Proof gains the oauth field and the new OauthProof type; may_sign reads it first and keeps the two public sources as a disjunction behind it.
```

crates\/ports\/src\/lib\.rs

Extend

```text
The new GithubIdentityOAuthPort beside GithubPort: the authorize URL and the one code-for-identity exchange.
```

crates\/adapter\-github\/src\/lib\.rs

Extend

```text
Implements the new port over the existing client; the user token is used for one identity read and dropped.
```

crates\/adapter\-github\/src\/client\.rs

Extend

```text
The GitHub OAuth base-URL seam beside the existing API base, and the strict decoding of the token and identity bodies.
```

crates\/review\-ports\/src\/lib\.rs

Extend

```text
The in-flight GitHub authorization port, and the accounts write gains the OAuth proof recording.
```

crates\/review\-domain\/src\/github\_auth\.rs

Create

```text
The pure decisions of a GitHub authorization: its purpose as a closed sum, its expiry, and what a return with a given state, cookie and purpose may do.
```

crates\/review\-domain\/src\/lib\.rs

Extend

```text
Declares the new module.
```

crates\/adapter\-review\-store\/src\/schema\.rs

Extend

```text
Schema v3: web_sessions gains authority and opened_github_user_id, github_accounts gains oauth_proven_at, github_auth_requests is created, and the verdict carries the migration chain. The session columns are added here, in one migration, although slice S2 is their first reader.
```

crates\/adapter\-review\-store\/src\/github\_accounts\.rs

Extend

```text
Records the OAuth proof event, and counts it as a claim in the one-owner check.
```

crates\/adapter\-review\-store\/src\/github\_auth\.rs

Create

```text
The in-flight rows: insert, single-use read within ten minutes, and expiry.
```

crates\/adapter\-review\-store\/src\/lib\.rs

Extend

```text
Declares the new module and runs the v3 migration step.
```

crates\/adapter\-review\-store\/src\/expiry\.rs

Extend

```text
Sweeps expired GitHub authorization rows beside the existing sweeps.
```

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

Create

```text
Start a connect from an ATProto session, and the one callback that matches the stored purpose and the browser cookie.
```

crates\/openlore\-review\-app\/src\/routes\/github\.rs

Extend

```text
The GitHub page gains the Connect GitHub action and shows each account standing: proven by its connection, proven by its bio, or needing a re-check.
```

crates\/openlore\-review\-app\/src\/routes\/signin\.rs

Extend

```text
The router gains the connect and callback routes.
```

crates\/openlore\-review\-app\/src\/proof\_sources\.rs

Extend

```text
Reads the stored OAuth proof for the repo owner account in this request; it decides first and costs no GitHub request, so a proven account reads nothing more.
```

crates\/openlore\-review\-app\/src\/routes\/review\.rs

Extend

```text
The per-request publish gate passes the OAuth proof into OwnerProofRead.
```

crates\/openlore\-review\-app\/src\/config\.rs

Extend

```text
GITHUB_OAUTH_CLIENT_ID and the GitHub OAuth base-URL seam.
```

crates\/openlore\-review\-app\/src\/wiring\.rs

Extend

```text
Reads the client secret from SECRETS_DIR, wires the new adapter, and refuses at startup when either input is missing.
```

crates\/review\-domain\/src\/views\/github\.rs

Extend

```text
The Connect action and the per-account standing on the GitHub page.
```

crates\/openlore\-review\-app\/Cargo\.toml

Extend

```text
The new acceptance test targets for this slice and for the v3 migration contract test.
```

xtask\/src\/check\_arch\/authority\_evidence\_only\_from\_adapters\.rs

Extend

```text
Its evidence-type list gains OauthProof.
```

xtask\/src\/check\_arch\/review\_accounts\_write\_only\_in\_github\_route\.rs

Extend

```text
Its allowed set gains the new GitHub OAuth route.
```

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs

Extend

```text
The owner-table list gains github_auth_requests.
```

tests\/acceptance\/review\_app\_github\_connect\.rs

#### Verification

```text
cargo test -p openlore-review-app --test review_app_github_connect
cargo test -p claim-domain authority
cargo test -p adapter-review-store
cargo test -p review-domain
cargo test -p openlore-review-app --test review_app_store_v3_migration
cargo xtask check-arch
```

#### Supports

tests\/acceptance\/support\/review\_app\/mod\.rs

tests\/acceptance\/support\/review\_app\/github\_oauth\.rs

tests\/acceptance\/support\/review\_app\/app\.rs

tests\/acceptance\/support\/review\_app\/html\.rs

crates\/test\-support\/src\/fake\_github\.rs

crates\/test\-support\/src\/fake\_github\_accounts\.rs

tests\/acceptance\/review\_app\_store\_v3\_migration\.rs

tests\/acceptance\/review\_app\_store\_v2\_fixture\.rs

tests\/fixtures\/review\-app\-store\-v2\/README\.md

tests\/fixtures\/review\-app\-store\-v2\/store\/review\-app\.duckdb

tests\/fixtures\/review\-app\-store\-v2\/store\/review\-app\.duckdb\.wal

tests\/fixtures\/review\-app\-store\-v2\/accounts\.txt

tests\/fixtures\/review\-app\-store\-v2\/chosen\-repos\.txt

tests\/fixtures\/review\-app\-store\-v2\/imported\-repos\.txt

tests\/fixtures\/review\-app\-store\-v2\/pending\.txt

tests\/fixtures\/review\-app\-store\-v2\/published\.txt

#### Public oracle

```text
Priya is signed in to the real review app with her ATProto account, her GitHub bio holds no DID at all, and her GitHub account owns a repo OpenLore has suggested a claim from. She presses Connect GitHub on the GitHub page, GitHub asks her to approve an identity-only authorization, and she approves. Then she presses Publish on that suggestion and confirms.
```

```text
After the return, the GitHub page lists that account as linked and proven, with no instruction to edit a bio. The publish passes the ownership gate and the claim record is in her own PDS repo, read back with the address and CID the preview showed. Her GitHub bio is still empty, and no GitHub token is held anywhere the app can be asked for one.
```

```text
With the publish gate still reading only the bio and the profile links, the publish is refused as proof-no-longer-holds and her PDS repo holds no new record; with the connection recorded but not counted as proof, the same refusal. Either way the oracle fails.
```

##### Promises

P1

#### Prefactoring

```text
L4: replace the schema verdict single MigrateFromV1 case with a verdict that carries the ordered migration steps from the recorded version, still answering exactly one step for a v1 file and nothing for a v2 file. No column and no DDL changes in this move. It makes adding the v3 step a list entry instead of a new case, which is the change this slice then makes.
```

```text
Which store files are admitted, migrated and refused, observed from outside the module: the frozen v1 fixture still opens, every v1 row is kept as it was, every table reads, and a start cut off before the commit leaves the file at the version it arrived with and the next start migrates it. The preservation oracle is deliberately NOT schema.rs's own in-file version test, which the earlier record named: that test is inside the file the move rewrites, it spells the verdict's cases in its assertions, and the v3 behaviour change then moved it to v3 and dropped the MigrateFromV1 case, so its identity does not survive either step. crates/adapter-review-store/tests/migration_v1_to_v2.rs survives both: the move changes none of its text, and the later v3 change touched only the expected recorded version and one added struct field, never an observation.
```

crates\/adapter\-review\-store\/tests\/migration\_v1\_to\_v2\.rs

##### Verification

```text
cargo test -p adapter-review-store --test migration_v1_to_v2
cargo test -p openlore-review-app --test review_app_repos_and_accounts_core
```

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

OwnerProofRead

crates\/claim\-domain\/src\/authority\.rs\:68

Extend

```text
OwnerProofRead::Proof gains the oauth field and the new OauthProof type; may_sign reads it first and keeps the two public sources as a disjunction behind it.
```

GithubPort

crates\/ports\/src\/lib\.rs\:544

Extend

```text
The new GithubIdentityOAuthPort beside GithubPort: the authorize URL and the one code-for-identity exchange.
```

GithubPort

crates\/adapter\-github\/src\/lib\.rs\:1

Extend

```text
Implements the new port over the existing client; the user token is used for one identity read and dropped.
```

parse\_account\_profile

crates\/adapter\-github\/src\/client\.rs\:339

Extend

```text
The GitHub OAuth base-URL seam beside the existing API base, and the strict decoding of the token and identity bodies.
```

NewWebSession

crates\/review\-ports\/src\/lib\.rs\:213

Extend

```text
The in-flight GitHub authorization port, and the accounts write gains the OAuth proof recording.
```

github\_auth

crates\/review\-domain\/src\/github\_auth\.rs\:1

CreateNew

```text
The pure decisions of a GitHub authorization: its purpose as a closed sum, its expiry, and what a return with a given state, cookie and purpose may do.
```

pub mod signin

crates\/review\-domain\/src\/lib\.rs\:1

Extend

```text
Declares the new module.
```

CREATE\_WEB\_SESSIONS

crates\/adapter\-review\-store\/src\/schema\.rs\:97

Extend

```text
Schema v3: web_sessions gains authority and opened_github_user_id, github_accounts gains oauth_proven_at, github_auth_requests is created, and the verdict carries the migration chain. The session columns are added here, in one migration, although slice S2 is their first reader.
```

admission

crates\/adapter\-review\-store\/src\/github\_accounts\.rs\:85

Extend

```text
Records the OAuth proof event, and counts it as a claim in the one-owner check.
```

github\_auth

crates\/adapter\-review\-store\/src\/github\_auth\.rs\:1

CreateNew

```text
The in-flight rows: insert, single-use read within ten minutes, and expiry.
```

ReviewStore

crates\/adapter\-review\-store\/src\/lib\.rs\:303

Extend

```text
Declares the new module and runs the v3 migration step.
```

end\_web\_session

crates\/adapter\-review\-store\/src\/expiry\.rs\:1

Extend

```text
Sweeps expired GitHub authorization rows beside the existing sweeps.
```

github\_oauth

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs\:1

CreateNew

```text
Start a connect from an ATProto session, and the one callback that matches the stored purpose and the browser cookie.
```

verify

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:168

Extend

```text
The GitHub page gains the Connect GitHub action and shows each account standing: proven by its connection, proven by its bio, or needing a re-check.
```

page\_route

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:71

Extend

```text
The router gains the connect and callback routes.
```

read\_in\_request

crates\/openlore\-review\-app\/src\/proof\_sources\.rs\:101

Extend

```text
Reads the stored OAuth proof for the repo owner account in this request; it decides first and costs no GitHub request, so a proven account reads nothing more.
```

may\_sign

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:544

Extend

```text
The per-request publish gate passes the OAuth proof into OwnerProofRead.
```

github\_api\_base

crates\/openlore\-review\-app\/src\/config\.rs\:247

Extend

```text
GITHUB_OAUTH_CLIENT_ID and the GitHub OAuth base-URL seam.
```

parse\_secrets

crates\/openlore\-review\-app\/src\/wiring\.rs\:534

Extend

```text
Reads the client secret from SECRETS_DIR, wires the new adapter, and refuses at startup when either input is missing.
```

github\_step\_page

crates\/review\-domain\/src\/views\/github\.rs\:173

Extend

```text
The Connect action and the per-account standing on the GitHub page.
```

openlore\-review\-app

crates\/openlore\-review\-app\/Cargo\.toml\:60

Extend

```text
The new acceptance test targets for this slice and for the v3 migration contract test.
```

classify\_authority\_evidence

xtask\/src\/check\_arch\/authority\_evidence\_only\_from\_adapters\.rs\:125

Extend

```text
Its evidence-type list gains OauthProof.
```

classify\_review\_accounts\_write

xtask\/src\/check\_arch\/review\_accounts\_write\_only\_in\_github\_route\.rs\:14

Extend

```text
Its allowed set gains the new GitHub OAuth route.
```

classify\_review\_store\_sql\_literal

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs\:14

Extend

```text
The owner-table list gains github_auth_requests.
```

##### Impact

source module

crates\/claim\-domain\/src\/authority\.rs\:68

Changed

```text
OwnerProofRead::Proof gains the oauth field and the new OauthProof type; may_sign reads it first and keeps the two public sources as a disjunction behind it.
```

source module

crates\/ports\/src\/lib\.rs\:544

Changed

```text
The new GithubIdentityOAuthPort beside GithubPort: the authorize URL and the one code-for-identity exchange.
```

source module

crates\/adapter\-github\/src\/lib\.rs\:1

Changed

```text
Implements the new port over the existing client; the user token is used for one identity read and dropped.
```

source module

crates\/adapter\-github\/src\/client\.rs\:339

Changed

```text
The GitHub OAuth base-URL seam beside the existing API base, and the strict decoding of the token and identity bodies.
```

source module

crates\/review\-ports\/src\/lib\.rs\:213

Changed

```text
The in-flight GitHub authorization port, and the accounts write gains the OAuth proof recording.
```

source module

crates\/review\-domain\/src\/github\_auth\.rs\:1

Changed

```text
The pure decisions of a GitHub authorization: its purpose as a closed sum, its expiry, and what a return with a given state, cookie and purpose may do.
```

source module

crates\/review\-domain\/src\/lib\.rs\:1

Changed

```text
Declares the new module.
```

source module

crates\/adapter\-review\-store\/src\/schema\.rs\:97

Changed

```text
Schema v3: web_sessions gains authority and opened_github_user_id, github_accounts gains oauth_proven_at, github_auth_requests is created, and the verdict carries the migration chain. The session columns are added here, in one migration, although slice S2 is their first reader.
```

source module

crates\/adapter\-review\-store\/src\/github\_accounts\.rs\:85

Changed

```text
Records the OAuth proof event, and counts it as a claim in the one-owner check.
```

source module

crates\/adapter\-review\-store\/src\/github\_auth\.rs\:1

Changed

```text
The in-flight rows: insert, single-use read within ten minutes, and expiry.
```

source module

crates\/adapter\-review\-store\/src\/lib\.rs\:303

Changed

```text
Declares the new module and runs the v3 migration step.
```

source module

crates\/adapter\-review\-store\/src\/expiry\.rs\:1

Changed

```text
Sweeps expired GitHub authorization rows beside the existing sweeps.
```

source module

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs\:1

Changed

```text
Start a connect from an ATProto session, and the one callback that matches the stored purpose and the browser cookie.
```

source module

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:168

Changed

```text
The GitHub page gains the Connect GitHub action and shows each account standing: proven by its connection, proven by its bio, or needing a re-check.
```

source module

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:71

Changed

```text
The router gains the connect and callback routes.
```

source module

crates\/openlore\-review\-app\/src\/proof\_sources\.rs\:101

Changed

```text
Reads the stored OAuth proof for the repo owner account in this request; it decides first and costs no GitHub request, so a proven account reads nothing more.
```

source module

crates\/openlore\-review\-app\/src\/routes\/review\.rs\:544

Changed

```text
The per-request publish gate passes the OAuth proof into OwnerProofRead.
```

source module

crates\/openlore\-review\-app\/src\/config\.rs\:247

Changed

```text
GITHUB_OAUTH_CLIENT_ID and the GitHub OAuth base-URL seam.
```

source module

crates\/openlore\-review\-app\/src\/wiring\.rs\:534

Changed

```text
Reads the client secret from SECRETS_DIR, wires the new adapter, and refuses at startup when either input is missing.
```

source module

crates\/review\-domain\/src\/views\/github\.rs\:173

Changed

```text
The Connect action and the per-account standing on the GitHub page.
```

build metadata

crates\/openlore\-review\-app\/Cargo\.toml\:60

Changed

```text
The new acceptance test targets for this slice and for the v3 migration contract test.
```

architecture check

xtask\/src\/check\_arch\/authority\_evidence\_only\_from\_adapters\.rs\:125

Changed

```text
Its evidence-type list gains OauthProof.
```

architecture check

xtask\/src\/check\_arch\/review\_accounts\_write\_only\_in\_github\_route\.rs\:14

Changed

```text
Its allowed set gains the new GitHub OAuth route.
```

architecture check

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs\:14

Changed

```text
The owner-table list gains github_auth_requests.
```

##### Agreement

None.

##### Not applicable

None.

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

###### T7

```text
A store file written by the current v2 build is read whole by the v3 build: every account, suggestion, scan run, plan, repo choice, import and web session survives, and every pre-existing web session reads as ATProto authority, whether its authority column holds the migrated default or no value at all. The parties change apart because the file outlives the build that wrote it.
```

the review\-app\.duckdb schema\, versions 2 and 3

the v2 writer\: crates\/adapter\-review\-store\/src\/schema\.rs at the commit before the v3 step\, captured as a committed frozen fixture by the regenerator this slice adds\, tests\/acceptance\/review\_app\_store\_v2\_fixture\.rs\, which refuses to run unless the build it runs on writes schema v2

crates\/adapter\-review\-store\/src\/lib\.rs open path at v3\, reading through the real ports

```text
Open the frozen v2 fixture with the v3 build, then read every table through its real port and compare with the row set the fixture was built from; each pre-existing web session resolves with ATProto authority and keeps its owner and handle.
```

tests\/acceptance\/review\_app\_store\_v3\_migration\.rs

```text
cargo test -p openlore-review-app --test review_app_store_v3_migration
```

### S2

#### Targets

crates\/review\-domain\/src\/session\.rs

Create

```text
The session authority as a closed sum with its total parser, the per-route authority need, and the write witness with its one constructor.
```

crates\/review\-domain\/src\/lib\.rs

Extend

```text
Declares the new module.
```

crates\/review\-ports\/src\/lib\.rs

Extend

```text
NewWebSession becomes a two-case sum, WebSession carries the authority and the opening GitHub account, and the accounts reader gains oauth_connected_owner: the one read that answers which DID an OAuth-connected GitHub id belongs to. That read is a method on the existing accounts reader, not a new port: it asks the same question about the same table as the reads already there.
```

crates\/adapter\-review\-store\/src\/sessions\.rs

Extend

```text
Writes and reads the two new columns; only the ATProto case upserts the accounts row.
```

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs

Extend

```text
The sign-in arm: start a GitHub sign-in from a signed-out browser, and on return open a session for the one DID the account is connected to, or refuse and send the person to ATProto sign-in.
```

crates\/openlore\-review\-app\/src\/routes\/signin\.rs

Extend

```text
The exhaustive route-authority table, the step-up that mints a fresh ATProto session and ends the GitHub one, and the step-up prompt for an ATProto-only page.
```

crates\/openlore\-review\-app\/src\/executor\.rs

Extend

```text
Each of the four PDS write functions takes the write witness.
```

crates\/openlore\-review\-app\/src\/routes\/publish\.rs

Extend

```text
Builds the witness from the session before the write; a GitHub session gets the step-up prompt and no port is called.
```

crates\/openlore\-review\-app\/src\/routes\/retract\.rs

Extend

```text
Same, for a retraction.
```

crates\/openlore\-review\-app\/src\/routes\/share\.rs

Extend

```text
Same, for a share post.
```

crates\/openlore\-review\-app\/src\/routes\/github\_link\.rs

Extend

```text
Same, for publishing an identity link.
```

crates\/openlore\-review\-app\/src\/http\.rs

Extend

```text
Extended on the REPLY side, not the request side: a reply carries an ordered list of Set-Cookie headers instead of at most one, so a single reply can start the new session and clear the spent state binding in the same response. Without the list, the step-up and the GitHub return would each need two round trips or would leave a spent binding in the browser. The request side already carried the cookies it needed.
```

crates\/review\-domain\/src\/views\/landing\.rs

Extend

```text
The Sign in with GitHub action beside the handle field, offered unconditionally. The page cannot know whether this visitor's GitHub account is connected to an account here without sending her to GitHub first, so hiding or disabling the door would need a guess about who she is; an unconnected account is refused on return with its own message, which is where the fact is actually known.
```

crates\/review\-domain\/src\/views\/queue\.rs

Extend

```text
The step-up prompt a GitHub session sees. It names the KINDS of action that need an ATProto sign-in, not the single action that was just tried: the page is reached from seven routes, the person's next move is usually a different one of them, and naming the kinds tells her what the session can and cannot do rather than making her discover it one refusal at a time. It also states what is unchanged.
```

crates\/openlore\-review\-app\/Cargo\.toml

Extend

```text
The new acceptance test target for this slice.
```

xtask\/src\/check\_arch\/pds\_write\_needs\_write\_witness\.rs

Create

```text
The new rule: a PDS write is reachable only with a witness, the witness is built in one module, and it carries no serde or Default derive.
```

xtask\/src\/check\_arch\/every\_page\_route\_declares\_its\_authority\.rs

Create

```text
The new rule: the authority match names every route variant and holds no wildcard arm.
```

xtask\/src\/check\_arch\.rs

Extend

```text
Registers the two new rules in the check-arch run list, where every existing rule is registered.
```

crates\/adapter\-review\-store\/src\/github\_accounts\.rs

Extend

```text
oauth_connected_owner: given a GitHub numeric id, answer the one DID that has it connected and OAuth-proven, or nothing. The GitHub sign-in arm needs this read and the earlier target list did not name it. It belongs on the existing accounts reader beside the reads of the same table, so no new port and no new adapter appear.
```

crates\/openlore\-review\-app\/src\/routes\/confirm\.rs

Extend

```text
The confirm path holds the write witness instead of a bare owner DID, so the owner a confirm acts for and the authority it acts with cannot come apart; the step-up answer is given before any plan is taken. The earlier target list missed this file: the witness had to reach the four writes through it.
```

crates\/openlore\-review\-app\/src\/wiring\.rs

Extend

```text
Two new log events, a GitHub sign-in started and a step-up asked, and the refusal reason for a GitHub account connected to no account here. Each carries no browser, no state value, no DID and not even which action was refused.
```

crates\/review\-domain\/src\/signin\.rs

Extend

```text
SignInFailure gains GithubNotConnected, the refusal for a GitHub account that is connected to no account here, so the sign-in refusals stay one closed sum with one message per case.
```

crates\/adapter\-review\-store\/src\/kpi\.rs

Extend

```text
Its session fixtures move to the NewWebSession::Atproto case, which is what they always were; the two-case sum makes that explicit. No behaviour of this module changes.
```

crates\/adapter\-review\-store\/src\/purge\.rs

Extend

```text
Its session fixtures move to the NewWebSession::Atproto case, which is what they always were; the two-case sum makes that explicit. No behaviour of this module changes.
```

tests\/acceptance\/review\_app\_github\_sign\_in\.rs

#### Verification

```text
cargo test -p openlore-review-app --test review_app_github_sign_in
cargo test -p review-domain session
cargo test -p adapter-review-store sessions
cargo test -p openlore-review-app --test review_app_privacy_invariants
cargo test -p openlore-review-app --test review_app_queue_and_publish
cargo xtask check-arch
```

#### Supports

tests\/acceptance\/support\/review\_app\/mod\.rs

tests\/acceptance\/support\/review\_app\/github\_oauth\.rs

tests\/acceptance\/support\/review\_app\/app\.rs

tests\/acceptance\/support\/review\_app\/html\.rs

crates\/test\-support\/src\/fake\_github\.rs

#### Public oracle

```text
Three stimuli through the real app, each from a signed-out browser. Priya, whose GitHub account she connected in slice S1, presses Sign in with GitHub and approves at GitHub. Sam, whose GitHub account no DID has connected, does the same. Then Priya, holding the session her GitHub sign-in gave her, presses Publish and confirms on a pending suggestion.
```

```text
Priya lands in her own queue, named by her ATProto handle, with her pending suggestions. Sam sees a refusal that sends him to ATProto sign-in, holds no session cookie, and the app holds no account, no session and no suggestion for him. Priya publish press is answered by a request to sign in with ATProto first; her PDS repo holds no new record, and after she signs in with ATProto she holds a different session cookie than before and the publish then lands.
```

```text
If GitHub sign-in opened a session for an unconnected account, Sam would land in somebody queue. If the GitHub session could write, Priya record would be in her PDS before any ATProto sign-in. If the step-up reused her cookie, the cookie she held before the step-up would still resolve afterwards. Each is a failing assertion.
```

##### Promises

P2

P3

P4

#### Prefactoring

```text
L4: fold the same-origin dispatch in routes::signin::handle into one pure decision over the route, so the route list appears once instead of twice (the twenty-four-arm guard list and the fall-through forbidden list). Behaviour is unchanged: exactly the same routes need a same-origin post and exactly the same ones are forbidden without it. It makes the authority need a second field of the same per-route decision instead of a third copy of the list, which is the change this slice then makes.
```

```text
Which requests are forbidden: every state-changing page still refuses a cross-origin post with the same status and body, every read page still answers, and the CSRF and session refusals are unchanged.
```

tests\/acceptance\/review\_app\_privacy\_invariants\.rs

##### Verification

```text
cargo test -p openlore-review-app --test review_app_privacy_invariants
cargo test -p openlore-review-app --test review_app_core
```

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

session

crates\/review\-domain\/src\/session\.rs\:1

CreateNew

```text
The session authority as a closed sum with its total parser, the per-route authority need, and the write witness with its one constructor.
```

pub mod signin

crates\/review\-domain\/src\/lib\.rs\:1

Extend

```text
Declares the new module.
```

oauth\_connected\_owner

crates\/review\-ports\/src\/lib\.rs\:382

Extend

```text
NewWebSession becomes a two-case sum, WebSession carries the authority and the opening GitHub account, and the accounts reader gains oauth_connected_owner: the one read that answers which DID an OAuth-connected GitHub id belongs to. That read is a method on the existing accounts reader, not a new port: it asks the same question about the same table as the reads already there.
```

START\_WEB\_SESSION

crates\/adapter\-review\-store\/src\/sessions\.rs\:20

Extend

```text
Writes and reads the two new columns; only the ATProto case upserts the accounts row.
```

page\_route

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:71

Extend

```text
The exhaustive route-authority table, the step-up that mints a fresh ATProto session and ends the GitHub one, and the step-up prompt for an ATProto-only page.
```

execute\_publish

crates\/openlore\-review\-app\/src\/executor\.rs\:93

Extend

```text
Each of the four PDS write functions takes the write witness.
```

confirm\_publish

crates\/openlore\-review\-app\/src\/routes\/publish\.rs\:129

Extend

```text
Builds the witness from the session before the write; a GitHub session gets the step-up prompt and no port is called.
```

confirm\_retract

crates\/openlore\-review\-app\/src\/routes\/retract\.rs\:40

Extend

```text
Same, for a retraction.
```

confirm\_share

crates\/openlore\-review\-app\/src\/routes\/share\.rs\:40

Extend

```text
Same, for a share post.
```

publish\_link

crates\/openlore\-review\-app\/src\/routes\/github\_link\.rs\:45

Extend

```text
Same, for publishing an identity link.
```

set\_cookies

crates\/openlore\-review\-app\/src\/http\.rs\:184

Extend

```text
Extended on the REPLY side, not the request side: a reply carries an ordered list of Set-Cookie headers instead of at most one, so a single reply can start the new session and clear the spent state binding in the same response. Without the list, the step-up and the GitHub return would each need two round trips or would leave a spent binding in the browser. The request side already carried the cookies it needed.
```

SIGN\_IN\_LABEL

crates\/review\-domain\/src\/views\/landing\.rs\:34

Extend

```text
The Sign in with GitHub action beside the handle field, offered unconditionally. The page cannot know whether this visitor's GitHub account is connected to an account here without sending her to GitHub first, so hiding or disabling the door would need a guess about who she is; an unconnected account is refused on return with its own message, which is where the fact is actually known.
```

not\_yours\_message

crates\/review\-domain\/src\/views\/queue\.rs\:60

Extend

```text
The step-up prompt a GitHub session sees. It names the KINDS of action that need an ATProto sign-in, not the single action that was just tried: the page is reached from seven routes, the person's next move is usually a different one of them, and naming the kinds tells her what the session can and cannot do rather than making her discover it one refusal at a time. It also states what is unchanged.
```

openlore\-review\-app

crates\/openlore\-review\-app\/Cargo\.toml\:60

Extend

```text
The new acceptance test target for this slice.
```

pds\_write\_needs\_write\_witness

xtask\/src\/check\_arch\/pds\_write\_needs\_write\_witness\.rs\:1

CreateNew

```text
The new rule: a PDS write is reachable only with a witness, the witness is built in one module, and it carries no serde or Default derive.
```

every\_page\_route\_declares\_its\_authority

xtask\/src\/check\_arch\/every\_page\_route\_declares\_its\_authority\.rs\:1

CreateNew

```text
The new rule: the authority match names every route variant and holds no wildcard arm.
```

check\_workspace

xtask\/src\/check\_arch\.rs\:422

Extend

```text
check_workspace already runs every rule; the two new rules are registered there rather than in a second runner.
```

github\_oauth

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs\:1

CreateNew

```text
No existing module owns starting a GitHub sign-in and opening a session from its return: the repository has one sign-in door and routes/signin.rs owns that one. Slice S1 creates this module for the connect side and this slice adds the sign-in arm beside it, so the two GitHub OAuth starts and the one callback stay in one place instead of being split between a new module and the ATProto sign-in route.
```

oauth\_connected\_owner

crates\/adapter\-review\-store\/src\/github\_accounts\.rs\:178

Extend

```text
oauth_connected_owner: given a GitHub numeric id, answer the one DID that has it connected and OAuth-proven, or nothing. The GitHub sign-in arm needs this read and the earlier target list did not name it. It belongs on the existing accounts reader beside the reads of the same table, so no new port and no new adapter appear.
```

take\_confirmed\_plan

crates\/openlore\-review\-app\/src\/routes\/confirm\.rs\:46

Extend

```text
The confirm path holds the write witness instead of a bare owner DID, so the owner a confirm acts for and the authority it acts with cannot come apart; the step-up answer is given before any plan is taken. The earlier target list missed this file: the witness had to reach the four writes through it.
```

StepUpAsked

crates\/openlore\-review\-app\/src\/wiring\.rs\:123

Extend

```text
Two new log events, a GitHub sign-in started and a step-up asked, and the refusal reason for a GitHub account connected to no account here. Each carries no browser, no state value, no DID and not even which action was refused.
```

GithubNotConnected

crates\/review\-domain\/src\/signin\.rs\:116

Extend

```text
SignInFailure gains GithubNotConnected, the refusal for a GitHub account that is connected to no account here, so the sign-in refusals stay one closed sum with one message per case.
```

NewWebSession

crates\/adapter\-review\-store\/src\/kpi\.rs\:201

Extend

```text
Its session fixtures move to the NewWebSession::Atproto case, which is what they always were; the two-case sum makes that explicit. No behaviour of this module changes.
```

NewWebSession

crates\/adapter\-review\-store\/src\/purge\.rs\:119

Extend

```text
Its session fixtures move to the NewWebSession::Atproto case, which is what they always were; the two-case sum makes that explicit. No behaviour of this module changes.
```

##### Impact

source module

crates\/review\-domain\/src\/session\.rs\:1

Changed

```text
The session authority as a closed sum with its total parser, the per-route authority need, and the write witness with its one constructor.
```

source module

crates\/review\-domain\/src\/lib\.rs\:1

Changed

```text
Declares the new module.
```

source module

crates\/review\-ports\/src\/lib\.rs\:213

Changed

```text
NewWebSession becomes a two-case sum, WebSession carries the authority and the opening GitHub account, and the accounts reader gains oauth_connected_owner: the one read that answers which DID an OAuth-connected GitHub id belongs to. That read is a method on the existing accounts reader, not a new port: it asks the same question about the same table as the reads already there.
```

source module

crates\/adapter\-review\-store\/src\/sessions\.rs\:20

Changed

```text
Writes and reads the two new columns; only the ATProto case upserts the accounts row.
```

source module

crates\/openlore\-review\-app\/src\/routes\/github\_oauth\.rs\:1

Changed

```text
The sign-in arm: start a GitHub sign-in from a signed-out browser, and on return open a session for the one DID the account is connected to, or refuse and send the person to ATProto sign-in.
```

source module

crates\/openlore\-review\-app\/src\/routes\/signin\.rs\:71

Changed

```text
The exhaustive route-authority table, the step-up that mints a fresh ATProto session and ends the GitHub one, and the step-up prompt for an ATProto-only page.
```

source module

crates\/openlore\-review\-app\/src\/executor\.rs\:93

Changed

```text
Each of the four PDS write functions takes the write witness.
```

source module

crates\/openlore\-review\-app\/src\/routes\/publish\.rs\:129

Changed

```text
Builds the witness from the session before the write; a GitHub session gets the step-up prompt and no port is called.
```

source module

crates\/openlore\-review\-app\/src\/routes\/retract\.rs\:40

Changed

```text
Same, for a retraction.
```

source module

crates\/openlore\-review\-app\/src\/routes\/share\.rs\:40

Changed

```text
Same, for a share post.
```

source module

crates\/openlore\-review\-app\/src\/routes\/github\_link\.rs\:45

Changed

```text
Same, for publishing an identity link.
```

source module

crates\/openlore\-review\-app\/src\/http\.rs\:184

Changed

```text
Extended on the REPLY side, not the request side: a reply carries an ordered list of Set-Cookie headers instead of at most one, so a single reply can start the new session and clear the spent state binding in the same response. Without the list, the step-up and the GitHub return would each need two round trips or would leave a spent binding in the browser. The request side already carried the cookies it needed.
```

source module

crates\/review\-domain\/src\/views\/landing\.rs\:34

Changed

```text
The Sign in with GitHub action beside the handle field, offered unconditionally. The page cannot know whether this visitor's GitHub account is connected to an account here without sending her to GitHub first, so hiding or disabling the door would need a guess about who she is; an unconnected account is refused on return with its own message, which is where the fact is actually known.
```

source module

crates\/review\-domain\/src\/views\/queue\.rs\:60

Changed

```text
The step-up prompt a GitHub session sees. It names the KINDS of action that need an ATProto sign-in, not the single action that was just tried: the page is reached from seven routes, the person's next move is usually a different one of them, and naming the kinds tells her what the session can and cannot do rather than making her discover it one refusal at a time. It also states what is unchanged.
```

build metadata

crates\/openlore\-review\-app\/Cargo\.toml\:60

Changed

```text
The new acceptance test target for this slice.
```

architecture check

xtask\/src\/check\_arch\/pds\_write\_needs\_write\_witness\.rs\:1

Changed

```text
The new rule: a PDS write is reachable only with a witness, the witness is built in one module, and it carries no serde or Default derive.
```

architecture check

xtask\/src\/check\_arch\/every\_page\_route\_declares\_its\_authority\.rs\:1

Changed

```text
The new rule: the authority match names every route variant and holds no wildcard arm.
```

architecture check

xtask\/src\/check\_arch\.rs\:422

Changed

```text
Registers the two new rules.
```

source module

crates\/adapter\-review\-store\/src\/github\_accounts\.rs\:178

Changed

```text
oauth_connected_owner: given a GitHub numeric id, answer the one DID that has it connected and OAuth-proven, or nothing. The GitHub sign-in arm needs this read and the earlier target list did not name it. It belongs on the existing accounts reader beside the reads of the same table, so no new port and no new adapter appear.
```

source module

crates\/openlore\-review\-app\/src\/routes\/confirm\.rs\:46

Changed

```text
The confirm path holds the write witness instead of a bare owner DID, so the owner a confirm acts for and the authority it acts with cannot come apart; the step-up answer is given before any plan is taken. The earlier target list missed this file: the witness had to reach the four writes through it.
```

source module

crates\/openlore\-review\-app\/src\/wiring\.rs\:123

Changed

```text
Two new log events, a GitHub sign-in started and a step-up asked, and the refusal reason for a GitHub account connected to no account here. Each carries no browser, no state value, no DID and not even which action was refused.
```

source module

crates\/review\-domain\/src\/signin\.rs\:116

Changed

```text
SignInFailure gains GithubNotConnected, the refusal for a GitHub account that is connected to no account here, so the sign-in refusals stay one closed sum with one message per case.
```

source module

crates\/adapter\-review\-store\/src\/kpi\.rs\:201

Changed

```text
Its session fixtures move to the NewWebSession::Atproto case, which is what they always were; the two-case sum makes that explicit. No behaviour of this module changes.
```

source module

crates\/adapter\-review\-store\/src\/purge\.rs\:119

Changed

```text
Its session fixtures move to the NewWebSession::Atproto case, which is what they always were; the two-case sum makes that explicit. No behaviour of this module changes.
```

##### Agreement

None.

##### Not applicable

None.

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

None.

### S3

#### Targets

crates\/adapter\-review\-store\/src\/removal\.rs

Extend

```text
The account removal transaction also deletes the web sessions that account opened, so the account rows and its sessions go together or not at all.
```

crates\/adapter\-review\-store\/src\/purge\.rs

Extend

```text
The owner purge list gains github_auth_requests by owner_did_expected; its whole-table dump test gains the same table.
```

crates\/openlore\-review\-app\/src\/routes\/github\.rs

Extend

```text
The removal confirmation names that the sessions this GitHub account opened will end.
```

crates\/review\-domain\/src\/views\/github\.rs

Extend

```text
The wording of that confirmation.
```

crates\/openlore\-review\-app\/Cargo\.toml

Extend

```text
The new acceptance test target for this slice.
```

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs

Extend

```text
The removal module is allowed its web_sessions delete, scoped by owner and opener.
```

tests\/acceptance\/review\_app\_github\_access\_removed\.rs

#### Verification

```text
cargo test -p openlore-review-app --test review_app_github_access_removed
cargo test -p adapter-review-store removal
cargo test -p adapter-review-store purge
cargo test -p openlore-review-app --test review_app_lifecycle
cargo xtask check-arch
```

#### Supports

tests\/acceptance\/support\/review\_app\/mod\.rs

tests\/acceptance\/support\/review\_app\/github\_oauth\.rs

tests\/acceptance\/support\/review\_app\/app\.rs

crates\/test\-support\/src\/fake\_github\.rs

#### Public oracle

```text
Priya is signed in with GitHub in one browser and with ATProto in another. From the ATProto browser she removes that linked GitHub account and confirms. Then the first browser asks for its queue again, and somebody presses Sign in with GitHub for that same GitHub account. The same stimuli are repeated with Forget me instead of the removal.
```

```text
The first browser is sent to the landing page, signed in to nothing. The GitHub sign-in is refused and sends the person to ATProto sign-in. The ATProto session of the same DID, in the other browser, is still signed in after the account removal; after Forget me it is signed out too and the app holds no row for her.
```

```text
If the removal left the sessions alone, the first browser would still get her queue for up to thirty days, and the GitHub sign-in would still open her account. Either leaves its assertion failing.
```

##### Promises

P5

#### Prefactoring

None.

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

DELETE\_ACCOUNT

crates\/adapter\-review\-store\/src\/removal\.rs\:18

Extend

```text
The account removal transaction also deletes the web sessions that account opened, so the account rows and its sessions go together or not at all.
```

PURGE\_OWNER

crates\/adapter\-review\-store\/src\/purge\.rs\:15

Extend

```text
The owner purge list gains github_auth_requests by owner_did_expected; its whole-table dump test gains the same table.
```

verify

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:168

Extend

```text
The removal confirmation names that the sessions this GitHub account opened will end.
```

github\_step\_page

crates\/review\-domain\/src\/views\/github\.rs\:173

Extend

```text
The wording of that confirmation.
```

openlore\-review\-app

crates\/openlore\-review\-app\/Cargo\.toml\:60

Extend

```text
The new acceptance test target for this slice.
```

classify\_review\_store\_sql\_literal

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs\:14

Extend

```text
The removal module is allowed its web_sessions delete, scoped by owner and opener.
```

##### Impact

source module

crates\/adapter\-review\-store\/src\/removal\.rs\:18

Changed

```text
The account removal transaction also deletes the web sessions that account opened, so the account rows and its sessions go together or not at all.
```

source module

crates\/adapter\-review\-store\/src\/purge\.rs\:15

Changed

```text
The owner purge list gains github_auth_requests by owner_did_expected; its whole-table dump test gains the same table.
```

source module

crates\/openlore\-review\-app\/src\/routes\/github\.rs\:168

Changed

```text
The removal confirmation names that the sessions this GitHub account opened will end.
```

source module

crates\/review\-domain\/src\/views\/github\.rs\:173

Changed

```text
The wording of that confirmation.
```

build metadata

crates\/openlore\-review\-app\/Cargo\.toml\:60

Changed

```text
The new acceptance test target for this slice.
```

architecture check

xtask\/src\/check\_arch\/review\_app\_source\_rules\.rs\:14

Changed

```text
The removal module is allowed its web_sessions delete, scoped by owner and opener.
```

##### Agreement

None.

##### Not applicable

prefactoring

```text
No preserving move helps: the change adds one statement to a transaction that already deletes an account rows, and one entry to the purge list. There is nothing to extract, rename or move first, and any move would touch the very statements the slice changes.
```

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

None.

### S4

#### Targets

crates\/review\-domain\/src\/views\/landing\.rs

Extend

```text
The sign-in copy and the sign-in failure messages become provider-neutral: an ATProto handle on any server, with Blacksky as an example, and no message naming one provider as required. The words that name the Bluesky post or the bsky.app profile of a share stay, because they name that product and not the sign-in.
```

crates\/openlore\-review\-app\/Cargo\.toml

Extend

```text
The new acceptance test target for the behavioural half of this slice.
```

tests\/acceptance\/review\_app\_any\_atproto\_server\.rs

#### Verification

```text
cargo test -p openlore-review-app --test review_app_any_atproto_server
cargo test -p review-domain signin
cargo test -p openlore-review-app --test review_app_sign_in_and_ownership
```

#### Supports

tests\/acceptance\/support\/review\_app\/mod\.rs

tests\/acceptance\/support\/review\_app\/app\.rs

crates\/test\-support\/src\/fake\_atproto\.rs

#### Public oracle

```text
Rudy, whose handle is served by a second ATProto server and not by Bluesky, opens the landing page and signs in with his handle.
```

```text
He lands in his own queue, named by his handle, with his account opened on his own server. The landing page he came from asked for an ATProto handle on any server, offered Blacksky as an example, and no message he saw on the way told him he had to use Bluesky.
```

```text
If the sign-in path admitted only Bluesky-served handles, his sign-in would end at the handle-not-found refusal and the assertion on his queue page would fail. The wording half of the promise is not asserted by any test: it is a prose-only change, read by review and by source-blind EXAMINE.
```

##### Promises

P6

#### Prefactoring

None.

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

SIGN\_IN\_LABEL

crates\/review\-domain\/src\/views\/landing\.rs\:34

Extend

```text
The sign-in copy and the sign-in failure messages become provider-neutral: an ATProto handle on any server, with Blacksky as an example, and no message naming one provider as required. The words that name the Bluesky post or the bsky.app profile of a share stay, because they name that product and not the sign-in.
```

openlore\-review\-app

crates\/openlore\-review\-app\/Cargo\.toml\:60

Extend

```text
The new acceptance test target for the behavioural half of this slice.
```

##### Impact

source module

crates\/review\-domain\/src\/views\/landing\.rs\:34

Changed

```text
The sign-in copy and the sign-in failure messages become provider-neutral: an ATProto handle on any server, with Blacksky as an example, and no message naming one provider as required. The words that name the Bluesky post or the bsky.app profile of a share stay, because they name that product and not the sign-in.
```

build metadata

crates\/openlore\-review\-app\/Cargo\.toml\:60

Changed

```text
The new acceptance test target for the behavioural half of this slice.
```

##### Agreement

None.

##### Not applicable

prefactoring

```text
The slice changes string constants in one view module and adds no behaviour. There is no structure to move first, and a move would only churn the file the slice edits.
```

agreement

```text
No shared contract is touched: the changed values are user-facing prose in one Rust view module, read by no second producer or consumer, persisted nowhere and on no wire. The sign-in form field name and action path are unchanged.
```

##### Boundaries

None.

##### Observations

None.

##### Equality

None.

##### Constructors

None.

##### Laws

None.

##### Refuted

None.

##### Claims

None.

##### States

None.

##### Models

None.

##### Closure

None.

##### Risks

None.

##### Architectural tests

None.

##### Contract tests

None.

## ADRs

- 002 GitHub OAuth connection is the third ownership proof source\, durable\, decided inside the one permit decider — Accepted
- 003 Session authority\, the GitHub sign\-in door\, ATProto step\-up and the PDS\-write witness — Superseded by 005
- 004 Review\-app store v3 and the migration chain — Superseded by 006
- 005 Session authority\, the GitHub sign\-in door\, ATProto step\-up and the PDS\-write witness — Accepted
- 006 Review\-app store v3 and the migration chain — Accepted
