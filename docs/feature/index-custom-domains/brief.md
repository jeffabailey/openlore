# Product brief: index\-custom\-domains

## Request

```text
Allow a domain name to be added to the lambda deployment: the index hostname is a per-operator setting with no hard-coded default, extra names (e.g. the apex openlore.space) get a certificate and a CloudFront alias, DNS by Route 53 or by hand.
```

## Work

S

```text
Any operator deploys the scale-to-zero index under their own hostname and extra names, apex included, each served over TLS.
```

### Rework

None.

## Promises

### P1

Scenario

```text
Index served under every configured name
```

```text
an operator's descriptor names a primary index hostname and extra names, each with DNS either in a Route 53 zone or added by hand
```

```text
the operator applies prod-indexer and adds any by-hand records tofu prints
```

```text
search and /healthz answer over TLS on every configured name, apex included, with one certificate covering exactly those names, and no repository file other than the operator's descriptor names a deployment hostname
```

### P2

Scenario

```text
No hostname is assumed
```

```text
a descriptor without an index hostname
```

```text
the operator plans prod-indexer or runs deploy.sh
```

```text
both refuse and name the missing descriptor field; nothing falls back to a built-in hostname
```

## Scope

None.

```text
A website or any path other than search and /healthz at the apex; registering or moving domains; Cloudflare or Namecheap API automation.
```

## Decisions

```text
The primary hostname stays index.openlore.jeffbailey.us for this deployment; openlore.space (apex) is an extra name. (user, 2026-12-06)
```

#### Status

Confirmed


```text
openlore.space DNS stays at Namecheap: by-hand validation CNAME and apex ALIAS. Route 53 zones remain supported per name. (user, 2026-12-06)
```

#### Status

Confirmed


```text
The old host path (deploy.sh, health-timer.sh) also reads the hostname from the descriptor; every hard-coded trace leaves runtime code and tests. History docs stay as written. (user, 2026-12-06)
```

#### Status

Confirmed


## Journey

None.

## Slices

### S1

```text
With a descriptor naming a primary and extra hostnames, the planned certificate and distribution carry exactly those names, Route 53 names get records, by-hand names get printed records, and deploy.sh and health-timer.sh target the descriptor's primary; with the hostname missing, both refuse.
```

#### Promises

P1

P2

#### Depends on

None.

#### Slice work

S

```text
The index answers on openlore.space and on any operator's own names, with no hostname built into the repository.
```

##### Rework

None.
