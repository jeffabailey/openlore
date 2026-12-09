# Acceptance brief: index\-custom\-domains

## Slices

### S1

##### Covers

P1

```text
An operator's descriptor names one index hostname and no extra name, and the operator plans the index deployment.
```

```text
The planned certificate's primary name, the names that certificate covers and the names the edge answers on are exactly that one name.
```

```text
The index answers over TLS on the operator's own name, and on no name they did not choose.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl\:\:the\_index\_is\_served\_under\_the\_one\_name\_the\_operator\_listed

```text
The deployment also built some second certificate or edge for another name: only the one certificate and the one distribution the index edge uses are observed.
```

###### Obligations


##### Covers

P1

```text
An operator's descriptor names an index hostname and the bare apex of their own domain, and the operator plans the index deployment.
```

```text
One certificate covers exactly those two names and the index hostname stays its primary.
```

```text
Search and the health check are served under the operator's own name and under the bare apex of their domain.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl\:\:the\_index\_is\_served\_under\_the\_operators\_own\_name\_and\_the\_bare\_apex

```text
The names are served in some other order: the set of names and which one is primary are observed, not their order.
```

###### Obligations


##### Covers

P1

```text
An operator's descriptor names ten hostnames in all, the most one certificate carries, and the operator plans the index deployment.
```

```text
The one certificate covers all ten names and the edge answers on all ten.
```

```text
An operator with ten names gets every one of them served; none is silently dropped.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl\:\:ten\_names\_are\_served\_by\_the\_one\_certificate

```text
The names are served in some other order: the set of names is observed, not their order.
```

###### Obligations


##### Covers

P1

```text
Every name in the descriptor sits in a hosted zone the deployment itself controls, and the operator plans the deployment at the cut-over.
```

```text
No name is listed for the operator to add by hand, and the edge still answers on every listed name.
```

```text
An operator whose DNS already lives in the deployment's own zones has no record to add anywhere.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl\:\:names\_in\_a\_zone\_the\_operator\_controls\_need\_no\_record\_added\_by\_hand

```text
What each record carries is not observed here, only which names get one from the deployment.
```

###### Obligations


##### Covers

P1

```text
The descriptor keeps the index hostname's DNS at the operator's own provider and the apex in a hosted zone the deployment controls, and the operator plans the deployment.
```

```text
Only the name kept at the operator's own provider is listed for them to add, the records are made only for the apex, and the certificate still covers both names.
```

```text
The operator reads exactly which of their names still needs a record from them, and is not asked for the other one.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl\:\:only\_the\_name\_outside\_a\_zone\_is\_printed\_for\_the\_operator\_to\_add

```text
What each record carries is not observed here, only which names get one from the deployment.
```

###### Obligations


##### Covers

P1

```text
A name in the descriptor sits in a hosted zone the deployment controls, and the operator plans the deployment.
```

```text
The deployment makes the record that proves the name to the certificate authority and both address records pointing it at the edge, for exactly the names in such a zone and for no name kept at the operator's own provider.
```

```text
A name whose DNS the deployment holds starts answering without the operator touching DNS at all.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl\:\:names\_in\_a\_zone\_the\_operator\_controls\_need\_no\_record\_added\_by\_hand

```text
A record carries the wrong zone or the wrong target: which names get a record from the deployment is observed, their contents only after an apply.
```

###### Obligations


##### Covers

P2

```text
The descriptor names no index hostname at all, and the operator plans the index deployment.
```

```text
Planning stops at the rule that requires a named index hostname, and nothing is planned for any name.
```

```text
An operator who forgot to name their index is told which rule stopped them instead of getting someone else's name served.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_no\_index\_hostname\.tftest\.hcl\:\:planning\_refuses\_a\_descriptor\_that\_names\_no\_index\_hostname

```text
The rule's own message does not spell out the field to add: the rule that refused is observed, not its wording.
```

###### Obligations


##### Covers

P2

```text
The descriptor carries an index hostname with no characters in it, and the operator plans the index deployment.
```

```text
Planning stops at the rule that requires a named index hostname, and nothing is planned for any name.
```

```text
An empty name is refused by the same rule as a missing one, instead of reaching a certificate.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_empty\_name\.tftest\.hcl\:\:planning\_refuses\_an\_empty\_index\_hostname

```text
A name malformed in some other way, for instance with a space in it, may be judged by the lower-case rule instead: this case observes the empty name.
```

###### Obligations


##### Covers

P1

```text
The descriptor lists the same hostname as the index hostname and again as an extra name, and the operator plans the deployment.
```

```text
Planning stops at the rule that the listed names must all differ, and nothing is planned for any name.
```

```text
A name typed twice is refused before a certificate request that would be rejected anyway.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_duplicate\_name\.tftest\.hcl\:\:planning\_refuses\_the\_same\_name\_listed\_twice

```text
Two names differing only in case are judged by the lower-case rule instead.
```

###### Obligations


##### Covers

P1

```text
The descriptor lists eleven hostnames, one more than a certificate carries, and the operator plans the deployment.
```

```text
Planning stops at the rule that caps the number of names, and nothing is planned for any name.
```

```text
An operator over the limit is stopped before an apply that would fail half-way.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_eleven\_names\.tftest\.hcl\:\:planning\_refuses\_more\_names\_than\_one\_certificate\_carries

```text
The cap is a fixed number rather than the quota of the account in use.
```

###### Obligations


##### Covers

P1

```text
The descriptor lists a wildcard name covering every host under the operator's domain, and the operator plans the deployment.
```

```text
Planning stops at the rule that refuses a wildcard, and nothing is planned for any name.
```

```text
The index is never served under a name the operator did not spell out.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wildcard\_name\.tftest\.hcl\:\:planning\_refuses\_a\_wildcard\_name

```text
A wildcard in the middle of a name is judged by the lower-case rule instead: the leading wildcard is the case observed.
```

###### Obligations


##### Covers

P1

```text
The descriptor lists an extra name written with capital letters, and the operator plans the deployment.
```

```text
Planning stops at the rule that names must be lower-case DNS names, and nothing is planned for any name.
```

```text
A name that DNS would not answer to as written is refused, instead of a certificate nobody can use.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_upper\_case\_name\.tftest\.hcl\:\:planning\_refuses\_a\_name\_that\_is\_not\_lower\_case

```text
A name with characters DNS forbids altogether is accepted: this case observes the capital letters.
```

###### Obligations


##### Covers

P1

```text
The descriptor puts the index hostname into a hosted zone the deployment controls while the deployment is still on trial, and the operator plans it.
```

```text
Planning stops at the rule that keeps the index hostname out of a controlled zone before the cut-over, and nothing is planned for any name.
```

```text
Live traffic is never moved off the current host by an apply that was only meant to add a name.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_zoned\_primary\_in\_trial\.tftest\.hcl\:\:planning\_refuses\_moving\_the\_primary\_into\_a\_zone\_before\_the\_cut\_over

```text
The same descriptor at the cut-over is accepted, which is the neighbouring case, so this one alone cannot show that the trial state is the gate.
```

###### Obligations


##### Covers

P1

```text
The descriptor names a region the edge cannot take a certificate from, and the operator plans the deployment.
```

```text
Planning stops at the rule that fixes the region the edge certificate lives in, and nothing is planned for any name.
```

```text
An operator in the wrong region reads it at planning instead of at a failed apply.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wrong\_region\.tftest\.hcl\:\:planning\_refuses\_a\_region\_that\_cannot\_hold\_the\_edge\_certificate

```text
Every other resource would also have been planned in that region: the refusal, not the region of the rest, is observed.
```

###### Obligations


##### Covers

P1

```text
The operator's descriptor names an index hostname, an extra name and the PDS beside it, and during the trial, while the public name is still answered by the shared host, the operator asks the deployment to compare the two indexes and to bring the index back up on that host.
```

```text
Every request goes to the index hostname the descriptor names and to the PDS it names, and the shared host is told that same index hostname; no request and nothing sent to the host carries an extra name or any other name.
```

```text
The deployment commands work for an operator whose names are their own, with nothing built in.
```

##### Disposition

Tested

xtask\/tests\/scale\_to\_zero\_platform\.rs\:\:the\_deployment\_targets\_the\_names\_the\_operators\_descriptor\_lists

```text
A command that is not exercised here keeps a name of its own.
```

###### Obligations


##### Covers

P2

```text
The descriptor names no index hostname, and the operator runs a deployment command.
```

```text
The command stops with a refusal that names the missing descriptor field, and nothing is asked of the cloud account.
```

```text
An operator who forgot the field reads which field to add, and no account is touched in the meantime.
```

##### Disposition

Tested

xtask\/tests\/scale\_to\_zero\_platform\.rs\:\:a\_descriptor\_that\_names\_no\_index\_hostname\_stops\_the\_deployment

```text
The refusal is worded like one of the command's other refusals, so an operator reading only the exit status cannot tell them apart.
```

###### Obligations


##### Covers

P2

```text
The host health check runs where the install never left the index hostname behind.
```

```text
The check ends unsuccessfully and writes one health line reporting the index not live, with the missing hostname as the cause.
```

```text
A host that does not know which name it serves pages through the existing alarm instead of reporting health for a name of its own.
```

##### Disposition

Tested

xtask\/tests\/scale\_to\_zero\_platform\.rs\:\:the\_host\_health\_check\_refuses\_when\_it\_was\_never\_told\_the\_index\_hostname

```text
The alarm's own wiring is unchanged here: the line is observed, not the page it raises.
```

###### Obligations


##### Covers

P1

```text
Someone reads every file that runs in the deployment, its host files, its pipeline, the repository's own tools and scripts, and the tests, looking for the hostnames the operator's descriptor lists.
```

```text
No such file names any of them, and the descriptor itself names the index hostname.
```

```text
An operator changes or adds a deployment hostname by editing the descriptor alone.
```

##### Disposition

Tested

xtask\/tests\/scale\_to\_zero\_ci\.rs\:\:no\_runtime\_file\_names\_a\_descriptor\_hostname

```text
A hostname stays written in the documents and history under docs, which the design keeps as written, or lives only inside a built artifact rather than a source file.
```

###### Obligations


##### Covers

P1

```text
The operator applies the deployment, adds the printed records at their own provider, and asks for search and the health check on each configured name over TLS.
```

```text
Every configured name answers over TLS with a certificate that carries exactly the configured names, the bare apex included.
```

```text
Every name the operator chose really answers on the public internet, under a certificate no browser warns about.
```

##### Disposition

NotTested

```text
The observation needs a real cloud account, a certificate issued by a public authority and records at the operator's own DNS provider; before an apply the oracle can observe only the planned names. The design assigns the live check to the apply and to the independent examination that follows it.
```

the operator who applies the deployment

##### Covers

P1

```text
The descriptor keeps the DNS of both its names at the operator's own provider, and the operator plans the deployment.
```

```text
Both names are listed for the operator to add at their provider, the deployment makes no record itself, and the edge answers on both names.
```

```text
An operator whose DNS lives elsewhere reads both records to add, and nothing is attempted in their provider's name.
```

##### Disposition

Tested

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl\:\:the\_index\_is\_served\_under\_the\_operators\_own\_name\_and\_the\_bare\_apex

```text
A printed record is wrong or incomplete: which names need a record is observed, the record contents only after an apply.
```

###### Obligations


##### Covers

P1

```text
The operator's laptop sends the shared host the one index hostname their descriptor names, the host files are installed, and the host's health check then runs where that install put its files.
```

```text
The host is left that name, and nothing else, in the file the health check reads the name from, and the check asks about that name alone.
```

```text
The shared host serves and reports on the operator's own name, with no name built into the host either.
```

##### Disposition

Tested

xtask\/tests\/indexer\_deployment\_platform\.rs\:\:the\_install\_leaves\_the\_name\_it\_was\_sent\_where\_the\_health\_check\_reads\_it

```text
What the health line reports about the name is not read here: which name the check asks about is observed, not its verdict.
```

###### Obligations


## Expectations

### Rows

#### E1

##### Promises

P1

```text
After the operator applies prod-indexer and adds the by-hand DNS records the apply printed, a search request over HTTPS answers on the primary index hostname and on every extra name the descriptor lists, the bare apex name included.
```

```text
The promise's oracle does not show how long DNS and certificate issue take before a name starts to answer, nor whether each name returns the same index content rather than only some HTTP success; a name added to the descriptor after the first apply stays out of view.
```

yes

None.

```text
A descriptor with a primary hostname, at least one extra name and an apex name, plus the public HTTPS responses captured per name.
```

#### E2

##### Promises

P1

```text
/healthz answers over HTTPS with a healthy response on every name the descriptor configures, apex included, and not only on the primary hostname.
```

```text
The oracle does not show what /healthz reports when the index behind it is unhealthy, so a name that answers says nothing about whether the health answer is truthful.
```

yes

None.

```text
The /healthz response body and status captured over HTTPS for each configured name.
```

#### E3

##### Promises

P1

```text
The certificate served on a configured name covers exactly the descriptor's names: every configured name is present and no other name is included, so no client warns about a name mismatch on any of them.
```

```text
The oracle does not show certificate renewal, the choice between an apex entry and a wildcard, or what happens to the certificate when the operator removes a name from the descriptor.
```

yes

None.

```text
The served certificate subject and subject alternative names captured from a public TLS handshake on at least one configured name.
```

#### E4

##### Promises

P1

```text
For each configured name whose DNS is not in a Route 53 zone the operator controls, the apply output states the exact record the operator must add by hand; names inside a Route 53 zone need no manual record.
```

```text
The oracle does not show that a printed record is complete enough to work at a real external registrar, nor what the operator sees when a by-hand record is wrong, absent or added late.
```

yes

None.

```text
Captured apply output for a descriptor that mixes a Route 53 name with a name outside any controlled zone.
```

#### E5

##### Promises

P1

```text
The operator can change or add a deployment hostname by editing the descriptor alone: no other repository file, example or built-in default has to be touched for the new name to be served and for the old one to stop being advertised.
```

```text
Finite public observation cannot establish the global absence of a deployment hostname elsewhere in the repository or in a built artifact; this absence claim is referable to candidate review, and a served response can show only that one rename took effect.
```

yes

None.

```text
One observed rename driven by the descriptor only, plus a statement of which files the examiner could and could not inspect publicly.
```

#### E6

##### Promises

P2

```text
With a descriptor that names no index hostname, planning prod-indexer stops with a failure whose message names the missing descriptor field, so the operator reads what to add.
```

```text
The oracle does not show the message for a hostname that is present but empty or malformed, and it does not show that the refusal happens before any cloud resource is changed.
```

yes

yes

```text
Captured plan output and exit status for a descriptor with the index hostname removed, run apart from the configured-name observations.
```

#### E7

##### Promises

P2

```text
With that same descriptor, running deploy.sh stops with a failure that names the missing descriptor field instead of deploying anything.
```

```text
The oracle does not show deploy.sh behaviour when the hostname is present but DNS or the certificate is not yet ready, nor whether this refusal is distinguishable from its other failures.
```

yes

yes

```text
Captured deploy.sh output and exit status for the same hostname-less descriptor, run apart from the configured-name observations.
```

#### E8

##### Promises

P2

```text
Nothing falls back to a built-in hostname: with no hostname in the descriptor the operator never finds the index reachable, or configured, under a name they did not choose.
```

```text
A finite probe of candidate fallback names cannot prove that no built-in default exists anywhere; absence is observable only for the names the examiner thought to try.
```

yes

yes

```text
Probes of plausible default names after the refused plan or deploy, plus the list of names actually tried.
```

## Charter

None.

## Examination

### E1

not_examined

```text
Requires live AWS apply of prod-indexer, adding printed by-hand DNS records, and capturing public HTTPS search responses on primary, extra, and bare apex hostnames; no live AWS credentials or deployed target exist in this examination environment (O2).
```

### E2

not_examined

```text
Requires live AWS apply of prod-indexer, DNS propagation, and capturing public HTTPS /healthz status and body on every configured name including apex; no live AWS credentials or deployed target exist in this examination environment (O2).
```

### E3

not_examined

```text
Requires a public TLS handshake on a live deployed hostname to inspect served certificate subject and SANs; no live AWS deployment exists in this examination environment (O2) and mock-provider tofu test did not reach certificate planning (O6).
```

### E4

not_examined

```text
Could not prove live apply output or planned Route 53 / index_dns_by_hand split: live tofu plan failed at AWS STS authentication (O2), and bare mock_provider aws failed data.aws_iam_policy_document.*.json validation before resource/output planning (O6).
```

### E5

not_examined

```text
Could not prove descriptor-only rename end to end: live AWS apply unavailable (O2), deploy.sh with alpha/beta fixtures exited 2 printing usage help without a subcommand (O5), bare mock_provider tofu test failed IAM policy JSON validation (O6), and global hostname absence is referable to candidate review.
```

### E6

not_examined

```text
Could not prove prod-indexer plan refusal for hostname-less descriptor: live tofu plan failed at AWS STS authentication (O2) and bare mock_provider aws failed data.aws_iam_policy_document.*.json validation before reaching hostname preconditions (O6).
```

### E7

met

#### Observations

```text
Probe 1 (deploy.sh negative/isolated): Invoked deploy/indexer/deploy.sh with logging aws and curl shims first in PATH and OPENLORE_DESCRIPTOR set to four scratch fixtures lacking index_hostname.name ({}, {"index_hostname":""}, {"index_hostname":null}, {"index_hostname":"   "}). Every run exited 2 with message "deploy.sh: refusing: <path> has no index_hostname.name; add index_hostname {\"name\": \"<your index hostname>\", \"route53_zone_id\": null} to it". Zero calls to aws or curl were logged.
```

```text
Probe 2 (deploy.sh object-form edge cases and schema): Invoked deploy/indexer/deploy.sh with logging aws/curl shims and OPENLORE_DESCRIPTOR set to {"index_hostname":{"name":""}} and {"index_hostname":{"name":null}}; both exited 2 with "has no index_hostname.name" and zero external calls. With {"index_hostname":{"name":"   "}} (whitespace-only) and with valid {"index_hostname":{"name":"alpha.exam.invalid","route53_zone_id":null}} and beta.exam.invalid, deploy.sh passed the index_hostname.name check and exited 2 with "has no pds_hostname; add it to the descriptor" and zero external calls.
```

### E8

not_examined

```text
Partially observed for deploy.sh (refused without external calls in O1/O3), but could not prove tofu plan refusal without fallback (O2/O6) or probe live default hostnames after refused deploy; global absence is referable to candidate review.
```
