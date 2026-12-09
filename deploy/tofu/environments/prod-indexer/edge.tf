# The public edge: one allowlist in front of every path (D-STZ-21). Each behavior is its own block
# so each one can be read, and each allows every method: the function answers what is not allowed,
# with a 404.

# Every name the edge answers on comes from the operator's descriptor (ADR-007): index_hostname
# names the primary, index_extra_hostnames names the rest. No hostname is written in this file.

locals {
  # The listed names, primary first. Each field is read through try(), so a descriptor without
  # index_hostname still evaluates and is refused by index_rule_primary_named alone.
  index_primary_name  = try(local.descriptor.index_hostname.name, "")
  index_extra_entries = try(local.descriptor.index_extra_hostnames, [])
  index_extra_names   = [for extra in local.index_extra_entries : try(extra.name, "")]
  index_entries       = concat([try(local.descriptor.index_hostname, {})], local.index_extra_entries)
  index_names         = [for entry in local.index_entries : try(entry.name, "")]

  # Where each name's DNS lives. An absent or null route53_zone_id both mean the operator keeps
  # that name at their own provider. The grouping form keeps a name listed twice from failing
  # here, so index_rule_names_distinct is the rule that refuses it.
  index_zones_listed = { for entry in local.index_entries : try(entry.name, "") => try(entry.route53_zone_id, null)... }
  index_zone_of      = { for name, listed in local.index_zones_listed : name => listed[0] }

  index_zoned_names   = [for name in local.index_names : name if local.index_zone_of[name] != null]
  index_by_hand_names = [for name in local.index_names : name if local.index_zone_of[name] == null]

  # One local per rule below, so each rule is decided in one place: its own output's precondition
  # reads it, and so does the certificate-answered check at the end of this file.
  index_rule_primary_named_holds  = local.index_primary_name != ""
  index_rule_names_distinct_holds = length(local.index_names) == length(toset(local.index_names))
  index_rule_at_most_ten_holds    = length(local.index_names) <= 10
  index_rule_no_wildcard_holds    = length([for name in local.index_names : name if startswith(name, "*")]) == 0
  index_rule_lower_case_dns_holds = alltrue([
    for name in local.index_names :
    can(regex("^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$", name))
    if name != "" && !startswith(name, "*")
  ])
  index_rule_primary_unzoned_in_trial_holds = var.phase != "trial" || local.index_zone_of[local.index_primary_name] == null
  index_rule_us_east_1_holds                = try(local.descriptor.aws_region, "") == "us-east-1"

  # Whether the descriptor passes every rule. A descriptor that fails one is refused by that
  # rule's own address, so no other check may add a second refusal to the same plan.
  index_rules_hold = alltrue([
    local.index_rule_primary_named_holds,
    local.index_rule_names_distinct_holds,
    local.index_rule_at_most_ten_holds,
    local.index_rule_no_wildcard_holds,
    local.index_rule_lower_case_dns_holds,
    local.index_rule_primary_unzoned_in_trial_holds,
    local.index_rule_us_east_1_holds,
  ])
}

# One rule, one address: a failed precondition names the rule that refused and fails the whole
# plan, so no certificate, alias or record is planned (ADR-007 decision 9). The rules are
# disjoint: each one tolerates the inputs another one judges.

output "index_rule_primary_named" {
  description = "The index hostname the descriptor names."
  value       = local.index_primary_name

  precondition {
    condition     = local.index_rule_primary_named_holds
    error_message = "WHAT: the descriptor names no index hostname: index_hostname.name is absent or empty. WHY: the deployment serves only the names the operator lists, and it must not fall back to a name built into the repository. HOW: put index_hostname {name = \"<your index hostname>\", route53_zone_id = <zone id or null>} in the descriptor this root reads, then plan again."
  }
}

output "index_rule_names_distinct" {
  description = "Every name the descriptor lists, primary first."
  value       = local.index_names

  precondition {
    condition     = local.index_rule_names_distinct_holds
    error_message = "WHAT: the descriptor lists the same name more than once across index_hostname and index_extra_hostnames. WHY: one certificate carries each name once, and a name repeated hides how many names the operator still has free. HOW: remove the repeated entry from index_extra_hostnames, then plan again."
  }
}

output "index_rule_at_most_ten" {
  description = "How many names the descriptor lists."
  value       = length(local.index_names)

  precondition {
    condition     = local.index_rule_at_most_ten_holds
    error_message = "WHAT: the descriptor lists more than ten names. WHY: one certificate carries ten names at most (ACM quota 'Domain names per ACM certificate'), so an apply would fail part-way at the certificate. HOW: list ten names at most, or raise the quota first and then raise this rule in a reviewed change."
  }
}

output "index_rule_no_wildcard" {
  description = "The names that start with a wildcard label; the rule holds when there are none."
  value       = [for name in local.index_names : name if startswith(name, "*")]

  precondition {
    condition     = local.index_rule_no_wildcard_holds
    error_message = "WHAT: the descriptor lists a wildcard name. WHY: the index must answer only under the names the operator writes down, never under every host below a domain. HOW: replace the wildcard with each name you want served, then plan again."
  }
}

output "index_rule_lower_case_dns" {
  description = "The listed names this rule judges: every name that is neither empty nor a wildcard."
  value       = [for name in local.index_names : name if name != "" && !startswith(name, "*")]

  precondition {
    condition     = local.index_rule_lower_case_dns_holds
    error_message = "WHAT: the descriptor lists a name that is not a lower-case DNS name. WHY: DNS does not answer to capital letters or to characters it forbids, so the certificate could not be used. HOW: write each name in lower case, with letters, digits, hyphens and dots only, then plan again."
  }
}

output "index_rule_primary_unzoned_in_trial" {
  description = "The hosted zone the descriptor gives the primary name, if any."
  value       = local.index_zone_of[local.index_primary_name]

  precondition {
    condition     = local.index_rule_primary_unzoned_in_trial_holds
    error_message = "WHAT: the descriptor puts the index hostname in a hosted zone this deployment controls while phase is trial. WHY: the alias record would move live search traffic off the host before the cut-over gates. HOW: leave index_hostname.route53_zone_id null until the cut-over, or set phase = cutover when you mean to move the traffic."
  }
}

output "index_rule_us_east_1" {
  description = "The region the descriptor names."
  value       = try(local.descriptor.aws_region, "")

  precondition {
    condition     = local.index_rule_us_east_1_holds
    error_message = "WHAT: the descriptor names a region other than us-east-1. WHY: CloudFront takes a viewer certificate only from us-east-1, so the edge could not use the certificate. HOW: set aws_region to us-east-1 in the descriptor, then plan again."
  }
}

# Validation waits on a record per name: this deployment makes it for a name in a hosted zone it
# controls, and prints it in index_dns_by_hand for a name the operator keeps elsewhere
# (D-STZ-34). The distribution takes the certificate through the validation, so the bootstrap's
# first apply stops at the certificate.
resource "aws_acm_certificate" "index" {
  domain_name               = local.index_primary_name
  subject_alternative_names = local.index_extra_names
  validation_method         = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

locals {
  # The record ACM asks for, per listed name. Every key comes from the descriptor, so a record is
  # made for each name in a zone here whatever ACM has answered; only the three fields come from
  # the certificate. A real plan has them as "known after apply", and coalesce keeps them so.
  #
  # The stand-in below is reached only where the provider answers an empty set for a name on the
  # certificate, which is `tofu test`'s mocked provider: ACM always answers for a DNS-validated
  # name. It stays an unusable name under .invalid (RFC 2606) and is loud in any plan that shows
  # it, so it cannot pass for a working record.
  index_validation_absent = {
    domain_name           = ""
    resource_record_name  = "acm-has-not-answered.invalid"
    resource_record_type  = "CNAME"
    resource_record_value = "acm-has-not-answered.invalid"
  }

  index_validation_of = {
    for name in distinct(local.index_names) : name => coalesce(
      one([
        for option in aws_acm_certificate.index.domain_validation_options : option
        if option.domain_name == name
      ]),
      merge(local.index_validation_absent, { domain_name = name }),
    )
  }

  # The by-hand names the certificate gave no validation record for, so they took the stand-in.
  # Zoned names are checked by the precondition on aws_route53_record.index_validation before any
  # Route 53 record is created; by-hand names are checked on output index_dns_by_hand below.
  index_validation_unanswered_by_hand = [
    for name in distinct(local.index_by_hand_names) : name
    if local.index_validation_of[name].resource_record_name == local.index_validation_absent.resource_record_name
  ]
}

resource "aws_route53_record" "index_validation" {
  for_each = toset(local.index_zoned_names)

  zone_id         = local.index_zone_of[each.key]
  name            = local.index_validation_of[each.key].resource_record_name
  type            = local.index_validation_of[each.key].resource_record_type
  records         = [local.index_validation_of[each.key].resource_record_value]
  ttl             = 60
  allow_overwrite = true

  lifecycle {
    precondition {
      condition     = !local.index_rules_hold || local.index_validation_of[each.key].resource_record_name != local.index_validation_absent.resource_record_name
      error_message = "WHAT: aws_acm_certificate.index gave no DNS validation record for ${each.key}. WHY: a name the certificate does not answer for never validates, and creating a Route 53 record from the stand-in would put an unusable acm-has-not-answered.invalid entry in DNS and leave the certificate pending. HOW: read the plan for aws_acm_certificate.index, check that ${each.key} is on it, delete any acm-has-not-answered.invalid record this apply created, and plan again once the certificate answers for it."
    }
  }
}

resource "aws_route53_record" "index_alias_a" {
  for_each = toset(local.index_zoned_names)

  zone_id = local.index_zone_of[each.key]
  name    = each.key
  type    = "A"

  alias {
    name                   = aws_cloudfront_distribution.index.domain_name
    zone_id                = aws_cloudfront_distribution.index.hosted_zone_id
    evaluate_target_health = false
  }
}

resource "aws_route53_record" "index_alias_aaaa" {
  for_each = toset(local.index_zoned_names)

  zone_id = local.index_zone_of[each.key]
  name    = each.key
  type    = "AAAA"

  alias {
    name                   = aws_cloudfront_distribution.index.domain_name
    zone_id                = aws_cloudfront_distribution.index.hosted_zone_id
    evaluate_target_health = false
  }
}

resource "aws_acm_certificate_validation" "index" {
  certificate_arn = aws_acm_certificate.index.arn

  # ACM is asked to read the records this deployment makes only after they exist. For a name the
  # operator keeps at their own provider, the apply waits here until that record is added.
  depends_on = [aws_route53_record.index_validation]
}

# The records the operator adds at their own DNS provider, one per name with no hosted zone here.
output "index_dns_by_hand" {
  description = "Per name the operator keeps at their own provider: the record ACM reads, and the edge address the name points at."
  value = {
    for name in distinct(local.index_by_hand_names) : name => {
      validation_name   = local.index_validation_of[name].resource_record_name
      validation_type   = local.index_validation_of[name].resource_record_type
      validation_value  = local.index_validation_of[name].resource_record_value
      cloudfront_target = aws_cloudfront_distribution.index.domain_name
    }
  }

  # The stand-in above keeps the locals readable for a descriptor a rule already refuses; it must
  # never reach a plan. Zoned names are refused before record creation by aws_route53_record.index_validation;
  # this precondition refuses unanswered by-hand names before they are printed. A descriptor that
  # fails a rule is left to that rule's own address, so a refused plan still names exactly one rule.
  precondition {
    condition     = !local.index_rules_hold || length(local.index_validation_unanswered_by_hand) == 0
    error_message = "WHAT: aws_acm_certificate.index gave no DNS validation record for these by-hand names the descriptor lists: ${join(", ", local.index_validation_unanswered_by_hand)}. WHY: a name the certificate does not answer for never validates, and a record made from the stand-in would put an unusable .invalid entry in DNS and leave the certificate pending. HOW: read the plan for aws_acm_certificate.index, check that every name in index_hostname and index_extra_hostnames is on it, delete any acm-has-not-answered.invalid record this apply created, and plan again once the certificate answers for each name."
  }
}

resource "aws_cloudfront_function" "edge" {
  name    = "openlore-index-edge"
  runtime = "cloudfront-js-2.0"
  comment = "Search and the health check; 404 to everything else."
  publish = true
  code    = file("${path.module}/edge-function.js")
}

# CloudFront has no wildcard here, so deploy.sh's edge check asserts no other x-amzn- header
# survives. CloudFront refuses to remove x-amzn-requestid and x-amzn-errortype (InvalidArgument,
# 2026-12-07), and they are on its disallowed list for edge functions, so nothing at the edge can
# strip them: those two may reach clients (design change, see docs/backlog.md).
resource "aws_cloudfront_response_headers_policy" "strip" {
  name = "openlore-index-strip"

  remove_headers_config {
    items {
      header = "x-amzn-trace-id"
    }
    items {
      header = "x-amzn-remapped-content-length"
    }
    items {
      header = "x-amzn-remapped-connection"
    }
    items {
      header = "x-amzn-remapped-date"
    }
    items {
      header = "x-amzn-remapped-x-amzn-requestid"
    }
  }
}

data "aws_cloudfront_cache_policy" "caching_disabled" {
  name = "Managed-CachingDisabled"
}

data "aws_cloudfront_origin_request_policy" "all_viewer_except_host" {
  name = "Managed-AllViewerExceptHostHeader"
}

resource "aws_cloudfront_distribution" "index" {
  enabled         = true
  aliases         = local.index_names
  price_class     = "PriceClass_100"
  http_version    = "http2and3"
  is_ipv6_enabled = true

  origin {
    origin_id   = "search-live"
    domain_name = trimsuffix(trimprefix(aws_lambda_function_url.search_live.function_url, "https://"), "/")

    custom_origin_config {
      http_port              = 80
      https_port             = 443
      origin_protocol_policy = "https-only"
      origin_ssl_protocols   = ["TLSv1.2"]
      origin_read_timeout    = 10
    }
  }

  ordered_cache_behavior {
    path_pattern               = "/xrpc/org.openlore.appview.searchClaims"
    target_origin_id           = "search-live"
    viewer_protocol_policy     = "redirect-to-https"
    allowed_methods            = ["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT"]
    cached_methods             = ["GET", "HEAD"]
    cache_policy_id            = data.aws_cloudfront_cache_policy.caching_disabled.id
    origin_request_policy_id   = data.aws_cloudfront_origin_request_policy.all_viewer_except_host.id
    response_headers_policy_id = aws_cloudfront_response_headers_policy.strip.id

    function_association {
      event_type   = "viewer-request"
      function_arn = aws_cloudfront_function.edge.arn
    }
  }

  ordered_cache_behavior {
    path_pattern               = "/healthz"
    target_origin_id           = "search-live"
    viewer_protocol_policy     = "redirect-to-https"
    allowed_methods            = ["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT"]
    cached_methods             = ["GET", "HEAD"]
    cache_policy_id            = data.aws_cloudfront_cache_policy.caching_disabled.id
    origin_request_policy_id   = data.aws_cloudfront_origin_request_policy.all_viewer_except_host.id
    response_headers_policy_id = aws_cloudfront_response_headers_policy.strip.id

    function_association {
      event_type   = "viewer-request"
      function_arn = aws_cloudfront_function.edge.arn
    }
  }

  # Everything else: the function always answers this one with a 404.
  default_cache_behavior {
    target_origin_id           = "search-live"
    viewer_protocol_policy     = "redirect-to-https"
    allowed_methods            = ["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT"]
    cached_methods             = ["GET", "HEAD"]
    cache_policy_id            = data.aws_cloudfront_cache_policy.caching_disabled.id
    origin_request_policy_id   = data.aws_cloudfront_origin_request_policy.all_viewer_except_host.id
    response_headers_policy_id = aws_cloudfront_response_headers_policy.strip.id

    function_association {
      event_type   = "viewer-request"
      function_arn = aws_cloudfront_function.edge.arn
    }
  }

  restrictions {
    geo_restriction {
      restriction_type = "none"
    }
  }

  viewer_certificate {
    acm_certificate_arn      = aws_acm_certificate_validation.index.certificate_arn
    ssl_support_method       = "sni-only"
    minimum_protocol_version = "TLSv1.2_2021"
  }

  # lambda stop owns this value, so an apply never undoes a stop (D-STZ-18d).
  lifecycle {
    ignore_changes = [enabled]
  }
}
