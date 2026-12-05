# Product brief: github\-and\-atproto\-sign\-in

## Request

```text
I want users to be able to login to openlore with their github account as well as their bluesky account. (Answers: GitHub sign-in opens the same DID account; any ATProto provider such as Blacksky must work, not only Bluesky; GitHub OAuth counts as GitHub ownership proof instead of the DID-in-bio check; GitHub permission is identity only; a GitHub session must sign in with ATProto before it can publish, retract or share; only GitHub accounts linked through GitHub OAuth can sign in.)
```

## Work

L

```text
People sign in to the OpenLore review app with GitHub or with any ATProto account, and only an ATProto sign-in can write to their PDS.
```

### Rework

None.

## Promises

### P1

Outcome

```text
While signed in with ATProto, a person can connect a GitHub account through GitHub OAuth that asks for identity only and keeps no GitHub token. The connection links that account to the DID and counts as proof of GitHub ownership for the publish gate, in place of the DID-in-bio check.
```

### P2

Outcome

```text
A person whose GitHub account is linked to a DID through GitHub OAuth can sign in to the review app with GitHub and lands in that DID's account.
```

### P3

Outcome

```text
GitHub sign-in with a GitHub account that has no GitHub OAuth link to a DID is refused, changes nothing, and sends the person to ATProto sign-in.
```

### P4

Outcome

```text
A session opened with GitHub can view, scan, review, decline, edit and choose repos. It cannot publish, retract, share, publish an identity link, add or remove a GitHub account, or forget the account. For those actions the app asks for ATProto sign-in first and writes nothing to the PDS before it.
```

### P5

Outcome

```text
Removing a linked GitHub account, or forgetting the account, ends every session that GitHub account opened and stops later GitHub sign-in with it.
```

### P6

Outcome

```text
A person with a handle on any ATProto server, for example Blacksky, can sign in. The sign-in page and its messages do not tell the person that they must use Bluesky.
```

## Scope

```text
The hosted review app (crates/openlore-review-app) sign-in: GitHub OAuth sign-in and connect, session authority, ATProto step-up, provider-neutral ATProto sign-in text.
```

```text
GitHub-only accounts with no DID; GitHub repo or org permissions (R4 admin-of-org repos); keeping GitHub tokens; sign-in to the local CLI viewer; changing the public sameAs identity-link proof readers use.
```

## Decisions

```text
GitHub sign-in opens the existing account of the one DID the GitHub account is OAuth-linked to; a GitHub session cannot write to the PDS, add or remove identities, or forget the account without ATProto sign-in first (user, 2026-12-05).
```

#### Status

Confirmed


```text
GitHub OAuth connection is ownership proof for the publish gate in place of the DID-in-bio check; the bio check stays for accounts not connected through OAuth; GitHub permission is identity only (user, 2026-12-05).
```

#### Status

Confirmed


## Journey

None.

## Slices

### S1

```text
Signed in with ATProto, the person connects a GitHub account through GitHub OAuth; the account shows as linked and proven, and a publish from one of its repos passes the gate with no DID in the bio.
```

#### Promises

P1

#### Depends on

None.

#### Slice work

M

```text
Proving GitHub ownership no longer needs a bio edit, and the OAuth link that GitHub sign-in needs exists.
```

##### Rework

None.

### S2

```text
The person signs in with a GitHub-OAuth-linked GitHub account and lands in the DID's account; an unlinked GitHub account is refused; a PDS-writing action asks for ATProto sign-in first.
```

#### Promises

P2

P3

P4

#### Depends on

S1

#### Slice work

M

```text
People sign in with GitHub, and a GitHub account takeover cannot write to their PDS.
```

##### Rework

None.

### S3

```text
After the linked GitHub account is removed, or the account is forgotten, its GitHub sessions no longer resolve and GitHub sign-in with it is refused.
```

#### Promises

P5

#### Depends on

S2

#### Slice work

S

```text
A person can take away a GitHub account's access at once.
```

##### Rework

None.

### S4

```text
The sign-in page asks for an ATProto handle on any server, names Blacksky as an example, and its messages name no single provider.
```

#### Promises

P6

#### Depends on

None.

#### Slice work

S

```text
Blacksky and other ATProto users see that they can sign in.
```

##### Rework

None.
