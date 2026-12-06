# Architecture brief: index\-custom\-domains

## Paradigm

procedural

## Shared records

### Decisions

#### D1

```text
Descriptor deploy/environments/<env>.json owns every index hostname: index_hostname {name, route53_zone_id} required; index_extra_hostnames optional list of the same shape. No other repository file carries a default hostname (ADR decision 1).
```

#### D2

```text
edge.tf: one ordered name set (primary, then extras) feeds aws_acm_certificate.index (domain_name = primary, subject_alternative_names = extras) and aws_cloudfront_distribution.index aliases; a lifecycle precondition on the certificate refuses missing primary, duplicates, non-lower-case-DNS names, wildcards and more than 10 names.
```

#### D3

```text
DNS per name: route53_zone_id set -> aws_route53_record validation + alias A/AAAA to the distribution; null -> output index_dns_by_hand {name -> validation CNAME, cloudfront target}. aws_acm_certificate_validation has no validation_record_fqdns and depends_on the Route 53 validation records.
```

#### D4

```text
deploy.sh reads .index_hostname.name and .pds_hostname from the descriptor (OPENLORE_DESCRIPTOR overrides the path) with jq -e and refuses when absent; host mode receives INDEX_HOST from the laptop's SSM command and refuses when absent; host_install writes $CONFIG/index-host; health-timer.sh reads it and refuses when missing.
```

#### D5

```text
Formal verification not applicable: no state, ordering or progress claim; L1/L2 are equalities over a finite static name set fully decided by tofu plan. Checked by a native xtask test over the tofu text plus tofu validate/plan. No Quint/TLA+ model.
```

#### D6

```text
Preconditions also refuse (a) route53_zone_id on the primary while var.phase = trial, because that alias record would move live traffic off the host before the cutover gates, and (b) a descriptor aws_region other than us-east-1, because CloudFront accepts only us-east-1 certificates. Both states become unplannable rather than documented.
```

#### D7

```text
Probe 2026-12-06 (local-dev, OpenTofu v1.11.14; CI pins 1.12.6): argv 'tofu init -backend=false -input=false && tofu test' on a minimal root with mock_provider "aws" and override_data for data.terraform_remote_state.prod, fixture descriptors via var.descriptor_file -> exit 0, 'two_names pass, duplicate_refused pass, 2 passed'. Mutant (SANs -> []) -> two_names fail, '1 passed, 1 failed'. Resolves: tofu test can be the real-HCL oracle for L1-L3 without AWS credentials. Executor: tests run in the local-dev VM (this Mac is not AP14Q62T6C4043); the workspace is copied in, not mounted.
```

#### D8

```text
Public addresses for L2 (amended 2026-12-06 after the S1 oracle finding): the tofu-made records are aws_route53_record.index_validation, aws_route53_record.index_alias_a and aws_route53_record.index_alias_aaaa, each for_each keyed by hostname over exactly the names with a route53_zone_id. Output index_dns_by_hand is keyed by exactly the other names. The oracle asserts the key sets of all four, so both directions of the partition are observed.
```

#### D9

```text
Amended 2026-12-06 after oracle review F2 (replaces the single certificate precondition in the earlier decisions): each L3 rule is its own checkable address, an output carrying one precondition: output.index_rule_primary_named (index_hostname.name present and non-empty), output.index_rule_names_distinct, output.index_rule_at_most_ten, output.index_rule_no_wildcard, output.index_rule_lower_case_dns, output.index_rule_primary_unzoned_in_trial, output.index_rule_us_east_1. The rules are disjoint: each tolerates the inputs another rule judges (lower_case_dns skips empty and '*.'-names; every rule reads names through try() so a missing primary is judged only by primary_named), and the edge locals evaluate without error for any fixture, so a refusal fixture fails exactly its one rule. Any failed precondition fails the whole plan, so no certificate or alias is planned; the certificate carries no precondition of its own. The address names the rule, which gives E6 its falsifier on the plan port.
```

#### D10

```text
Amended 2026-12-06 after oracle review F1: tofu test skips the remaining runs of a file after an error-class result, so the oracle is split. tests/edge_names.tftest.hcl holds the L1 runs; tests/edge_dns.tftest.hcl holds the L2 runs (and the zoned-primary-accepted-at-cutover run); each L3 refusal fixture has its own file tests/refuse_<fixture>.tftest.hcl. Before craft, the L2 runs also report setup-class 'undeclared' diagnostics for the declared-not-built addresses (aws_route53_record.index_*, output.index_dns_by_hand, output.index_rule_*); static references cannot be softened by try(), so each such run must also carry at least one semantic assertion over an address that exists today, which gives it a semantic RED.
```

### Constraints

#### K1

```text
At most 10 names per certificate (ACM default quota 'Domain names per ACM certificate' = 10, read 2026-12-06 via Service Quotas).
```

#### K2

```text
CloudFront takes exactly one viewer certificate; ACM for CloudFront must be in us-east-1 (descriptor aws_region is us-east-1).
```

#### K3

```text
The edge allowlist (edge-function.js, ADR-083) stays method+path only; every alias gets the same three requests and 404 for all else.
```

#### K4

```text
This deployment's primary keeps route53_zone_id null until the cutover runbook flips DNS (D-STZ-34 by-hand path stays).
```

#### K5

```text
route53_zone_id is optional in every name object: absent or null both mean by hand (read with try(..., null)); index_extra_hostnames absent means empty.
```

#### K6

```text
The primary hostname stays index.openlore.jeffbailey.us for this deployment; openlore.space (apex) is an extra name. (user, 2026-12-06)
```

#### K7

```text
openlore.space DNS stays at Namecheap: by-hand validation CNAME and apex ALIAS. Route 53 zones remain supported per name. (user, 2026-12-06)
```

#### K8

```text
The old host path (deploy.sh, health-timer.sh) also reads the hostname from the descriptor; every hard-coded trace leaves runtime code and tests. History docs stay as written. (user, 2026-12-06)
```

### Reuse

aws\_route53\_record \(module pds pattern\)

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

CreateNew

```text
No Route 53 record exists in prod-indexer; the PDS module's records live in another root and state (D-STZ-28 forbids cross-root planning), so prod-indexer owns its own optional records.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl

CreateNew

```text
No tofu test exists in the repository (git ls-files *.tftest.hcl is empty); xtask text parsing cannot evaluate HCL expressions, so it cannot own L1-L3.
```

pds\_hostname

deploy\/environments\/prod\.json\:4

Extend

```text
The descriptor already documented as the single source of every name and read by all three tofu roots; it gains index_hostname and index_extra_hostnames.
```

aws\_acm\_certificate

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf\:12

Extend

```text
The existing certificate and distribution become set-driven; no second edge.
```

ALLOWED

deploy\/tofu\/environments\/prod\-indexer\/edge\-function\.js\:4

Reuse

```text
Method+path allowlist is host-agnostic; serves every alias unchanged.
```

distribution\_summary

deploy\/indexer\/lambda\.sh\:452

Reuse

```text
Finds the distribution by INDEX_HOST alias membership; still correct with extra aliases since the primary stays in the set.
```

descriptor

deploy\/tofu\/environments\/prod\-indexer\/main\.tf\:6

Extend

```text
Already decodes the descriptor; the path moves behind var.descriptor_file for fixtures.
```

phase

deploy\/tofu\/environments\/prod\-indexer\/variables\.tf\:7

Extend

```text
Existing variables file; adds descriptor_file and phase feeds the zoned-primary precondition.
```

index\.openlore\.jeffbailey\.us

deploy\/tofu\/environments\/prod\/indexer\.tf\:9

Extend

```text
Comment rewritten to name the descriptor.
```

INDEX\_HOST

deploy\/indexer\/deploy\.sh\:45

Extend

```text
Existing variable now resolved from the descriptor; host_install writes it for the timer.
```

HOST\=

deploy\/indexer\/host\/health\-timer\.sh\:48

Extend

```text
Existing variable now read from CONFIG/index-host.
```

PDS\_HOSTNAME

deploy\/indexer\/host\/index\.caddy\:3

Extend

```text
Comment only.
```

TOFU\_VERSION

\.github\/workflows\/deploy\-pds\-check\.yml\:42

Extend

```text
Existing tofu job gains the tofu test step with the same pinned version.
```

index\.openlore\.jeffbailey\.us

deploy\/README\.md\:254

Extend

```text
Indexer section reworded to the descriptor's hostname.
```

index\.openlore\.jeffbailey\.us

deploy\/indexer\/README\.md\:3

Extend

```text
Same rewording.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/all\_names\_zoned\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/duplicate\_name\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/eleven\_names\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/empty\_name\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/no\_index\_hostname\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_and\_apex\_by\_hand\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_by\_hand\_apex\_zoned\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_only\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/ten\_names\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/upper\_case\_name\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/wildcard\_name\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

index\_hostname

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/wrong\_region\.json

CreateNew

```text
No descriptor fixtures existed; the production descriptor cannot carry refusal cases.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl

CreateNew

```text
Split from edge_names so an error-class run cannot hide the others.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_no\_index\_hostname\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_empty\_name\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_duplicate\_name\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_eleven\_names\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wildcard\_name\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_upper\_case\_name\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wrong\_region\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

tftest

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_zoned\_primary\_in\_trial\.tftest\.hcl

CreateNew

```text
One refusal per file so each refusal's RED is observable.
```

### Impact

config

deploy\/environments\/prod\.json

Changed

```text
Gains index_hostname {name: index.openlore.jeffbailey.us, route53_zone_id: null} and index_extra_hostnames [{name: openlore.space, route53_zone_id: null}].
```

infrastructure

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

Changed

```text
local.index_domain literal replaced by the descriptor-derived name set; certificate SANs, aliases, preconditions, optional Route 53 records, output index_dns_by_hand replaces index_certificate_validation.
```

infrastructure

deploy\/tofu\/environments\/prod\-indexer\/main\.tf

Changed

```text
Descriptor path via local from var.descriptor_file (null -> environments/prod.json) so tofu test can feed fixtures.
```

infrastructure

deploy\/tofu\/environments\/prod\-indexer\/variables\.tf

Changed

```text
Adds descriptor_file (string, default null).
```

infrastructure

deploy\/tofu\/environments\/prod\-indexer\/lambda\.tf

UnchangedCompatible

```text
The probe targets the distribution's own domain; no hostname here.
```

infrastructure

deploy\/tofu\/environments\/prod\-indexer\/outputs\.tf

UnchangedCompatible

```text
distribution_domain stays; index_dns_by_hand lives in edge.tf beside the certificate.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl

Changed

```text
New tofu test (mock aws provider, override_data for terraform_remote_state.prod) over fixture descriptors; the slice oracle.
```

infrastructure

deploy\/tofu\/bootstrap\/main\.tf

UnchangedCompatible

```text
Reads pds_hostname from the descriptor; jsondecode ignores the new keys.
```

infrastructure

deploy\/tofu\/environments\/prod\/main\.tf

UnchangedCompatible

```text
Reads the descriptor; new keys ignored.
```

infrastructure

deploy\/tofu\/environments\/prod\/indexer\.tf

Changed

```text
Comment naming the index hostname rewritten to refer to the descriptor.
```

script

deploy\/indexer\/deploy\.sh

Changed

```text
INDEX_HOST, PDS_URL, APP_URL from the descriptor (OPENLORE_DESCRIPTOR override) with refusal; host mode takes INDEX_HOST from the SSM command; host_install writes CONFIG/index-host.
```

script

deploy\/indexer\/lambda\.sh

UnchangedCompatible

```text
Consumes INDEX_HOST from deploy.sh; lookup by alias membership still finds the one distribution.
```

script

deploy\/indexer\/host\/health\-timer\.sh

Changed

```text
HOST read from CONFIG/index-host; refuses with a not-live health line when missing.
```

config

deploy\/indexer\/host\/index\.caddy

Changed

```text
Comment only; the site already receives the host from install_caddy_site.
```

ci

\.github\/workflows\/deploy\-pds\-check\.yml

Changed

```text
Adds tofu test for prod-indexer after the existing tofu validate loop (same pinned TOFU_VERSION 1.12.6); checked with act before push.
```

test

xtask\/tests\/scale\_to\_zero\_ci\.rs

Migrated

```text
the_edge_is_the_distribution_devops_set stops pinning the index_domain literal; asserts the set-driven aliases/certificate expressions.
```

test

xtask\/tests\/scale\_to\_zero\_platform\.rs

Migrated

```text
Fake CloudFront list and caddy adapt use a fixture hostname supplied through OPENLORE_DESCRIPTOR.
```

test

xtask\/tests\/indexer\_deployment\_platform\.rs

Migrated

```text
HostApp INDEXER host comes from a fixture descriptor, not the production literal.
```

test

xtask\/tests\/go\_live\_runbook\_drift\.rs

Migrated

```text
Runbook literal 'dig +short index.openlore.jeffbailey.us' becomes the README's descriptor-based form.
```

docs

deploy\/README\.md

Changed

```text
Indexer section names 'your index hostname' (descriptor index_hostname) with this deployment as the example; documents index_dns_by_hand and the Namecheap ALIAS / Route 53 choices.
```

docs

deploy\/indexer\/README\.md

Changed

```text
Same wording as deploy/README.md.
```

docs

docs\/product\/architecture\/brief\.md

Changed

```text
Edge section, C4 container label and residuality rows amended to the descriptor-owned name set (ADR-093).
```

docs

docs\/feature\/\*\*\, docs\/evolution\/\*\*\, docs\/adrs\/ADR\-0\[0\-9\]\[0\-9\] \(pre\-093\)

UnchangedCompatible

```text
History; chronology is never rewritten.
```

### Agreement

descriptor index\_hostname\/index\_extra\_hostnames

deploy\/environments\/prod\.json

Producer

Migrated

```text
Operator-owned producer gains the two fields.
```

descriptor index\_hostname\/index\_extra\_hostnames

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

Consumer

Migrated

```text
Reads both fields in the same commit.
```

descriptor index\_hostname\/index\_extra\_hostnames

deploy\/indexer\/deploy\.sh

Consumer

Migrated

```text
Reads index_hostname.name and pds_hostname in the same commit.
```

descriptor index\_hostname\/index\_extra\_hostnames

deploy\/tofu\/bootstrap\/main\.tf

Consumer

UnchangedCompatible

```text
Ignores unknown keys.
```

descriptor index\_hostname\/index\_extra\_hostnames

deploy\/tofu\/environments\/prod\/main\.tf

Consumer

UnchangedCompatible

```text
Ignores unknown keys.
```

host index\-host file \(CONFIG\/index\-host\)

deploy\/indexer\/deploy\.sh\:\:host\_install

Producer

Migrated

```text
Written by the same host_install run that installs the reader.
```

host index\-host file \(CONFIG\/index\-host\)

deploy\/indexer\/host\/health\-timer\.sh

Consumer

Migrated

```text
Installed together with the producer; an old installed timer keeps its literal until the next host install, which stays correct for this deployment.
```

SSM host command INDEX\_HOST

deploy\/indexer\/deploy\.sh

Producer

Migrated

```text
Laptop and host modes are the same file at the same commit.
```

### Not applicable

contract_tests

```text
Every producer and consumer of the changed contracts ships in one commit of one repository; the index-host file is written and read by files the same host_install run installs. The primary oracle covers them.
```

prefactoring

```text
No behaviour-preserving move makes the change easier: the only candidate (extracting the hostname literal) is itself the behaviour change, and each touched site changes once.
```

### Boundaries

```text
The operator's descriptor deploy/environments/<env>.json, consumed by 'tofu plan/apply' in deploy/tofu/environments/prod-indexer and by 'deploy.sh' (laptop).
```

#### Driven ports

```text
AWS ACM (certificate, DNS validation)
```

```text
AWS CloudFront (distribution aliases, viewer certificate)
```

```text
AWS Route 53 (optional per-name validation and alias records)
```

```text
Operator's DNS provider (by-hand records from output index_dns_by_hand)
```

```text
EC2 host via SSM Run Command (INDEX_HOST to deploy.sh host mode; CONFIG/index-host)
```

```text
Descriptor -> tofu locals -> AWS resources; descriptor -> deploy.sh -> lambda.sh / host files. Nothing reads a hostname from anywhere but the descriptor; no root reads another root's DNS.
```

#### Failures

##### B1

```text
Descriptor lacks or malforms index_hostname, or violates an L3 clause
```

Refusal

```text
tofu plan fails with the precondition's message naming the field or rule; nothing is created or changed.
```

##### B2

```text
deploy.sh: descriptor missing, unreadable or without index_hostname.name; host mode without INDEX_HOST
```

Refusal

```text
'refusing: <descriptor> has no index_hostname.name' (or 'host mode needs INDEX_HOST') on stderr, exit 1, no AWS or SSM call.
```

##### B3

```text
health-timer.sh finds no CONFIG/index-host
```

Refusal

```text
One indexer.host.health line with not_live=1 and cause index_host_missing; alarm A3 pages via the existing path.
```

##### B4

```text
A by-hand name's validation CNAME is not yet at the operator's DNS
```

Retry

```text
apply waits in aws_acm_certificate_validation and times out; the new certificate stays PENDING_VALIDATION, the distribution keeps the old certificate and aliases (create_before_destroy). Add the record from index_dns_by_hand and apply again.
```

##### B5

```text
Route 53 zone id does not own the name, or a name is attached to another CloudFront distribution (CNAMEAlreadyExists)
```

Refusal

```text
apply fails at the record or distribution update with the AWS error; the live distribution is unchanged.
```

##### B6

```text
Apex ALIAS at the DNS provider points elsewhere or is missing after a successful apply
```

Indeterminate

```text
https://<name>/healthz fails while https://<primary>/healthz passes; only DNS differs. The design cannot observe third-party DNS; the operator's check is 'dig +short <name>' against distribution_domain.
```

### Observations

```text
The set of names the edge serves: domain_name plus subject_alternative_names of aws_acm_certificate.index, and aliases of aws_cloudfront_distribution.index, as planned.
```

set of lower\-case DNS names

```text
Order of the extras; the primary is distinguished only by being domain_name and INDEX_HOST.
```

### Equality

the edge name\-set observation

```text
Two configurations are equal when their served name sets are equal as sets and their primary (domain_name, INDEX_HOST) is the same name; extra order and DNS mode do not matter to the served set.
```

### Constructors

None.

### Laws

#### L1

```text
L1: set(cert.domain_name + cert.subject_alternative_names) == set(distribution.aliases) == set(descriptor index_hostname.name + index_extra_hostnames[*].name).
```

Invariant

Infrastructure

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

##### Treatment

Finite

###### Cases

```text
primary only, no extras field
```

```text
primary + apex extra (this deployment shape)
```

```text
primary + 9 extras (10 names, the boundary)
```

```text
Finite: at most 10 names (L3), so representative descriptors decide it. Each run compares planned attributes with the fixture JSON names, not with the locals. Falsifier: aliases from a separate literal list, or extras dropped from the SANs, fails the assertion.
```

##### Evidence

None.

#### L2

```text
L2: names with route53_zone_id and keys of output index_dns_by_hand partition the name set (disjoint, union = all names); Route 53 validation and alias A/AAAA records exist exactly for the zoned names.
```

Invariant

Infrastructure

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

##### Treatment

Finite

###### Cases

```text
all by hand
```

```text
all zoned
```

```text
mixed: primary by hand, apex zoned
```

```text
Finite: three DNS-mode mixes cover the partition. Falsifier: a record for a by-hand name, or a by-hand entry for a zoned name, breaks disjointness.
```

##### Evidence

None.

#### L3

```text
L3: the plan refuses (precondition on aws_acm_certificate.index) a missing index_hostname.name, a duplicate, an upper-case/wildcard/non-DNS name, more than 10 names, a zoned primary while phase = trial, and aws_region != us-east-1.
```

Invariant

Infrastructure

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

##### Treatment

Finite

###### Cases

```text
missing index_hostname
```

```text
duplicate name
```

```text
11 names
```

```text
*.example.test
```

```text
zoned primary, phase=trial (and accepted with phase=cutover)
```

```text
aws_region us-west-2
```

```text
Finite: one fixture per clause. Falsifier: deleting any clause lets its fixture plan succeed, so its expect_failures run fails.
```

##### Evidence

None.

#### L4

```text
L4: deploy.sh's INDEX_HOST, PDS_URL and APP_URL equal the descriptor's index_hostname.name, https://<pds_hostname> and https://app.<pds_hostname>; without index_hostname.name deploy.sh exits non-zero naming the field before any AWS call; health-timer.sh without CONFIG/index-host exits non-zero and logs not_live.
```

Invariant

Infrastructure

deploy\/indexer\/deploy\.sh

##### Treatment

Finite

###### Cases

```text
fixture descriptor with index.example.test
```

```text
fixture without index_hostname
```

```text
host config without index-host
```

```text
Finite: three fixtures through the existing fake-aws script harness. Falsifier: a leftover literal or default makes the run target a name the fixture never listed.
```

##### Evidence

None.

### Refuted

None.

### Claims

#### C1

```text
Every name the descriptor lists, and no other, is served over TLS by the index edge.
```

```text
A listed name without TLS (browser refusal), or a served name the operator never listed (leaked default).
```

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

```text
deploy/environments/prod.json index_hostname and index_extra_hostnames satisfying L3
```

edge\.tf local index name set

aws\_acm\_certificate\.index\, aws\_cloudfront\_distribution\.index

```text
Planned cert names and aliases (tofu test); after apply, curl -fsS https://<name>/healthz for each name.
```

```text
Editing edge.tf to add a literal alias; caught by the architectural test and L1.
```

### States

None.

### Models

None.

### Closure

```text
descriptor names -> edge.tf locals -> aws_acm_certificate.index + aws_cloudfront_distribution.index -> https://<name>/healthz and search
```

Safety

Pass

DesignedNotBuilt

```text
L3 preconditions make missing/duplicate/invalid/over-quota/zoned-primary-in-trial/wrong-region sets unplannable; L1 forbids a cert/alias mismatch. Built by the tofu test fixtures in DELIVER.
```

##### Evidence

None.

```text
descriptor names -> edge.tf locals -> aws_acm_certificate.index + aws_cloudfront_distribution.index -> https://<name>/healthz and search
```

Inhabitation

Pass

DesignedNotBuilt

```text
The deployment's descriptor (index.openlore.jeffbailey.us by hand, openlore.space by hand) satisfies every L3 clause: 2 <= 10 names, distinct, lower-case DNS, primary unzoned, us-east-1.
```

##### Evidence

None.

```text
descriptor names -> edge.tf locals -> aws_acm_certificate.index + aws_cloudfront_distribution.index -> https://<name>/healthz and search
```

PublicReachability

Pass

DesignedNotBuilt

```text
deploy/environments/prod.json -> local name set (edge.tf) -> aws_acm_certificate.index SANs + aws_cloudfront_distribution.index aliases -> CloudFront viewer request -> edge function allowlist (unchanged, host-agnostic) -> search_live Function URL. Public port https://openlore.space/healthz after the operator's Namecheap CNAME and ALIAS; observed by deploy.sh lambda status/measure against each alias in DELIVER.
```

##### Evidence

None.

```text
descriptor names -> edge.tf locals -> aws_acm_certificate.index + aws_cloudfront_distribution.index -> https://<name>/healthz and search
```

Liveness

Pass

Indeterminate

```text
Not applicable as a design claim: the only progress is ACM issuance, which depends on third-party DNS the operator controls; the design promises only that the apply waits, fails safe and resumes on re-apply (failure row 4).
```

##### Evidence

None.

### Risks

#### Y1

Stressor

```text
Negates 'the operator adds every by-hand record before apply' (derivation set).
```

```text
The live distribution keeps its current certificate and aliases; search on the primary keeps working.
```

```text
The apply blocks at certificate validation and times out; the new certificate stays pending.
```

```text
The distribution switching to an unvalidated certificate, or losing the primary's TLS.
```

```text
Operator adds the record from index_dns_by_hand and re-applies.
```

operator \(deploy\/README\.md runbook\)

#### Y2

Stressor

```text
Negates 'ACM reuses an existing name's validation CNAME on certificate replacement' (derivation set).
```

```text
The old certificate serves until the new one validates (create_before_destroy).
```

```text
The primary needs a new validation record too; the apply waits.
```

```text
An outage during replacement.
```

```text
index_dns_by_hand lists the primary's record whenever it is by hand, so the operator sees any change.
```

operator

#### Y3

Bypass

```text
Negates 'the primary has no Route 53 zone until cutover' (derivation set): an operator sets route53_zone_id on the primary in phase trial.
```

```text
Traffic stays on the host until the cutover runbook flips DNS.
```

```text
The plan refuses with the precondition message.
```

```text
An apply that creates the primary's alias record and moves live traffic to Lambda before the cutover gates.
```

```text
None while phase is enforced; setting phase=cutover is the deliberate gate (lambda.sh cutover).
```

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf precondition

#### Y4

Stressor

```text
Negates 'the DNS provider can point an apex at CloudFront' (derivation set): Namecheap ALIAS unavailable or misbehaving.
```

```text
Primary unaffected; the certificate already covers the apex.
```

```text
The apex does not resolve to the edge.
```

```text
Any change to the distribution being needed to recover.
```

```text
Move openlore.space to Route 53 (set its route53_zone_id) or Cloudflare; descriptor-only change.
```

operator

#### Y5

Stressor

```text
Negates 'at most 10 names' (derivation set).
```

```text
The live distribution.
```

```text
The plan refuses.
```

```text
An apply that fails half-way at ACM.
```

```text
Raise the ACM quota, then raise the precondition bound in a reviewed change.
```

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

#### Y6

Stressor

```text
Walkthrough set (not used to derive): another account's distribution already claims a name (CNAMEAlreadyExists). Walkthrough only, not executed.
```

```text
The live distribution and certificate.
```

```text
apply fails at the distribution update.
```

```text
Partial alias sets on the live distribution.
```

```text
CloudFront updates aliases atomically, so the failed update leaves the old set. Operator resolves ownership (TXT-verified alias move) outside this design.
```

operator

#### Y7

Stressor

```text
Walkthrough set: the host still runs an old health-timer.sh with the literal after this change ships. Walkthrough only.
```

```text
Health lines for this deployment stay correct (same name).
```

```text
The literal survives on the host until the next host install.
```

```text
A wrong-host probe for a different operator: impossible, since an old timer exists only on this host.
```

```text
The next 'deploy.sh host install' replaces it; the host path ends at decommission.
```

operator

#### Y8

Stressor

```text
Walkthrough set: an operator copies the repo and forgets to edit the descriptor. Walkthrough only.
```

```text
No AWS resource is created under jeffbailey.us names by accident: the names are in the descriptor they copied, so plan shows them explicitly.
```

```text
The plan shows the copied names; ACM validation never completes for domains they do not own.
```

```text
A hidden default the operator cannot see.
```

```text
The descriptor is the only place names appear; the README's first step is to edit it.
```

operator \(deploy\/README\.md\)

#### Y9

SinglePointOfFailure

```text
One CloudFront distribution and one certificate for every name.
```

```text
Same as today: the edge was already one distribution.
```

```text
A bad certificate change fails the apply without touching the live certificate.
```

```text
Per-name isolation is not promised.
```

```text
Accepted: CloudFront allows one certificate per distribution.
```

design \(ADR\-093\)

#### Y10

Stressor

```text
Negates 'the probe's minimal root predicts the full prod-indexer root under tofu test' (unexecuted: the real root has an s3 backend block and ~40 resources under mock_provider).
```

```text
The design laws; only the oracle's mechanics are in question.
```

```text
DISTILL finds a resource that needs override_resource/override_data values (or a backend quirk) and adds them in the test file.
```

```text
Replacing the tofu test oracle with text parsing without returning the question to DESIGN.
```

```text
First DISTILL run of 'tofu -chdir=deploy/tofu/environments/prod-indexer test' against the real root resolves it; a failure that needs a root change returns to DESIGN.
```

nw\-acceptance\-designer \(DISTILL\)

### Architectural tests

#### T1

```text
No non-Markdown file under deploy/tofu, deploy/indexer, .github/workflows or xtask/tests contains any hostname the descriptor lists (index_hostname and every index_extra_hostnames name); the descriptor is the only owner. Covers files added later because it scans the trees, not a list.
```

xtask\/tests\/scale\_to\_zero\_ci\.rs\:\:no\_runtime\_file\_names\_a\_descriptor\_hostname

```text
cargo test -p xtask --test scale_to_zero_ci no_runtime_file_names_a_descriptor_hostname
```

### Contract tests

None.

## Slices

### S1

#### Targets

deploy\/environments\/prod\.json

Extend

None.

deploy\/tofu\/environments\/prod\-indexer\/edge\.tf

Extend

None.

deploy\/tofu\/environments\/prod\-indexer\/main\.tf

Extend

None.

deploy\/tofu\/environments\/prod\-indexer\/variables\.tf

Extend

None.

deploy\/tofu\/environments\/prod\/indexer\.tf

Extend

None.

deploy\/indexer\/deploy\.sh

Extend

None.

deploy\/indexer\/host\/health\-timer\.sh

Extend

None.

deploy\/indexer\/host\/index\.caddy

Extend

None.

\.github\/workflows\/deploy\-pds\-check\.yml

Extend

None.

deploy\/README\.md

Extend

None.

deploy\/indexer\/README\.md

Extend

None.

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl

Create

```text
Slice oracle; first tofu test in the repository.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/all\_names\_zoned\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/duplicate\_name\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/eleven\_names\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/empty\_name\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/no\_index\_hostname\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_and\_apex\_by\_hand\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_by\_hand\_apex\_zoned\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_only\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/ten\_names\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/upper\_case\_name\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/wildcard\_name\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/wrong\_region\.json

Create

```text
Descriptor fixture.
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl

Create

```text
L2 oracle runs, split from edge_names (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_no\_index\_hostname\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_empty\_name\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_duplicate\_name\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_eleven\_names\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wildcard\_name\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_upper\_case\_name\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wrong\_region\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_zoned\_primary\_in\_trial\.tftest\.hcl

Create

```text
One L3 refusal per file (F1).
```

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_names\.tftest\.hcl

#### Verification

```text
tofu -chdir=deploy/tofu/environments/prod-indexer init -backend=false -input=false
tofu -chdir=deploy/tofu/environments/prod-indexer test
cargo test -p xtask --test scale_to_zero_ci --test scale_to_zero_platform --test indexer_deployment_platform --test go_live_runbook_drift
```

#### Supports

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_\<fixture\>\.tftest\.hcl \(one file per L3 refusal fixture\)

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/\<twelve descriptor files\>

xtask\/tests\/scale\_to\_zero\_platform\.rs \(fake\-aws deploy\.sh harness\, OPENLORE\_DESCRIPTOR fixture\)

xtask\/tests\/scale\_to\_zero\_ci\.rs\:\:no\_runtime\_file\_names\_a\_descriptor\_hostname

#### Public oracle

```text
tofu -chdir=deploy/tofu/environments/prod-indexer test with fixture descriptors (primary only; primary + apex extra by hand; mixed Route 53 / by hand; 10 names; each L3 refusal), and deploy.sh run through the fake-aws harness with OPENLORE_DESCRIPTOR pointing at a fixture.
```

```text
Planned aws_acm_certificate.index names == aws_cloudfront_distribution.index aliases == fixture names; Route 53 records exactly for zoned names and index_dns_by_hand exactly for the rest; each L3 fixture fails at the certificate precondition; deploy.sh targets the fixture's primary and refuses a fixture without index_hostname; no runtime file contains a descriptor hostname.
```

```text
Re-introducing the index.openlore.jeffbailey.us literal (or any default) in edge.tf, deploy.sh or health-timer.sh, dropping extras from SANs or aliases, or deleting a precondition clause makes at least one run fail.
```

##### Promises

P1

P2

#### Prefactoring

None.

#### Records

##### Decisions

None.

##### Constraints

None.

##### Reuse

None.

##### Impact

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/all\_names\_zoned\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/duplicate\_name\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/eleven\_names\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/empty\_name\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/no\_index\_hostname\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_and\_apex\_by\_hand\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_by\_hand\_apex\_zoned\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/primary\_only\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/ten\_names\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/upper\_case\_name\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/wildcard\_name\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/fixtures\/wrong\_region\.json

Changed

```text
Descriptor fixture (example.test names) for the tofu test runs.
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/edge\_dns\.tftest\.hcl

Changed

```text
New oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_no\_index\_hostname\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_empty\_name\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_duplicate\_name\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_eleven\_names\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wildcard\_name\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_upper\_case\_name\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_wrong\_region\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
```

test

deploy\/tofu\/environments\/prod\-indexer\/tests\/refuse\_zoned\_primary\_in\_trial\.tftest\.hcl

Changed

```text
New refusal oracle file (F1 split).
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

## ADRs

- 007 Index hostnames come from the environment descriptor\; extra names and DNS by Route 53 or by hand — Proposed
