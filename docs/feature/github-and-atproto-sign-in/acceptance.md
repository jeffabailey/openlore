# Acceptance brief: github\-and\-atproto\-sign\-in

## Slices

None.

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
