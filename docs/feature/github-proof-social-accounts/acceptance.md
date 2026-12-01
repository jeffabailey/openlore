# Acceptance brief: github\-proof\-social\-accounts

## Slices

None.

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

#### E14

##### Promises

P4

```text
The published proof a reader can read states the public facts needed to repeat it: which GitHub account, which source proved it (the social-accounts link or the bio token), and which DID.
```

```text
The oracle does not see whether the published record is actually reachable by an outside reader, nor whether real public endpoints impose authentication or rate limits that stop a reader from repeating the check at all.
```

yes

None.

None.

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

## Charter

None.

## Examination

None.
