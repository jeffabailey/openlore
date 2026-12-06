# The names the index answers on, as the operator's descriptor lists them (L1, L2, L3).
#
# Each run plans this root against one fixture descriptor under tests/fixtures and compares
# the planned certificate and distribution with the names in that JSON file, never with the
# root's own expressions. No AWS account, credential or network is involved: the aws provider
# is mocked and the prod root's remote state is overridden.

mock_provider "aws" {
  # A mocked policy document would be a random string, and every role and bucket policy in the
  # root refuses that before any name is compared.
  mock_data "aws_iam_policy_document" {
    defaults = {
      json = "{\"Version\":\"2012-10-17\",\"Statement\":[]}"
    }
  }

  # Wherever the root hands one resource's ARN to another, a random string is not an ARN.
  mock_resource "aws_iam_role" {
    defaults = {
      arn = "arn:aws:iam::091153021562:role/openlore-fixture"
    }
  }

  mock_resource "aws_lambda_alias" {
    defaults = {
      arn = "arn:aws:lambda:us-east-1:091153021562:function:openlore-fixture:live"
    }
  }

  mock_resource "aws_cloudfront_function" {
    defaults = {
      arn = "arn:aws:cloudfront::091153021562:function/openlore-fixture"
    }
  }

  mock_resource "aws_acm_certificate" {
    defaults = {
      arn = "arn:aws:acm:us-east-1:091153021562:certificate/11111111-1111-1111-1111-111111111111"
    }
  }
}

# The seed image the first apply takes; the deployment owns the image afterwards.
variables {
  bootstrap_image_uri = "091153021562.dkr.ecr.us-east-1.amazonaws.com/openlore-indexer@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
}

override_data {
  target = data.terraform_remote_state.prod
  values = {
    outputs = {
      indexer_log_group           = "/openlore/fixture/indexer"
      indexer_repo_dids_parameter = "/openlore/fixture/indexer/repo-dids"
      backup_alarm_topic_arn      = "arn:aws:sns:us-east-1:091153021562:openlore-fixture-alarms"
    }
  }
}

# The runs that read the by-hand DNS output come last: a run that cannot evaluate at all
# stops the ones after it, so the refusals stay observable while that output is being built.

run "the_index_is_served_under_the_one_name_the_operator_listed" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/primary_only.json"
  }

  assert {
    condition     = aws_acm_certificate.index.domain_name == jsondecode(file("tests/fixtures/primary_only.json")).index_hostname.name
    error_message = "WHAT: the certificate's primary name is not the index hostname the descriptor names. WHY: the operator's own name must be the primary of the one certificate the edge serves, with no hostname built into the deployment. HOW: take the certificate's domain_name from the descriptor's index_hostname.name."
  }

  assert {
    condition = toset(aws_cloudfront_distribution.index.aliases) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_only.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_only.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the names the edge answers on are not the names the descriptor lists. WHY: an operator who lists one name gets exactly that name served, and no name they never chose. HOW: build the distribution's aliases from the descriptor's index_hostname and index_extra_hostnames, in that order."
  }

  assert {
    condition = toset(concat(
      [aws_acm_certificate.index.domain_name],
      tolist(aws_acm_certificate.index.subject_alternative_names),
      )) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_only.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_only.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the certificate does not cover exactly the names the descriptor lists. WHY: a name without TLS makes every browser refuse it, and a name the operator never listed is a leaked default. HOW: set domain_name to the primary and subject_alternative_names to the extra names, with nothing else."
  }
}

run "ten_names_are_served_by_the_one_certificate" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/ten_names.json"
  }

  assert {
    condition = toset(aws_cloudfront_distribution.index.aliases) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/ten_names.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/ten_names.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the ten names the descriptor lists are not the names the edge answers on. WHY: ten names is what one certificate carries, and an operator who lists ten expects all ten served. HOW: build the distribution's aliases from the descriptor's index_hostname and index_extra_hostnames, in that order."
  }

  assert {
    condition = toset(concat(
      [aws_acm_certificate.index.domain_name],
      tolist(aws_acm_certificate.index.subject_alternative_names),
      )) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/ten_names.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/ten_names.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the certificate does not cover exactly the ten names the descriptor lists. WHY: ten names is the accepted boundary, so none of them may be dropped from the certificate. HOW: set domain_name to the primary and subject_alternative_names to the nine extra names."
  }
}

run "planning_refuses_a_descriptor_that_names_no_index_hostname" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/no_index_hostname.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_an_empty_index_hostname" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/empty_name.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_the_same_name_listed_twice" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/duplicate_name.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_more_names_than_one_certificate_carries" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/eleven_names.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_a_wildcard_name" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/wildcard_name.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_a_name_that_is_not_lower_case" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/upper_case_name.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_moving_the_primary_into_a_zone_before_the_cut_over" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/all_names_zoned.json"
    phase           = "trial"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "planning_refuses_a_region_that_cannot_hold_the_edge_certificate" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/wrong_region.json"
  }

  expect_failures = [aws_acm_certificate.index]
}

run "the_index_is_served_under_the_operators_own_name_and_the_bare_apex" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/primary_and_apex_by_hand.json"
  }

  assert {
    condition     = aws_acm_certificate.index.domain_name == jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname.name
    error_message = "WHAT: the certificate's primary name is not the index hostname the descriptor names. WHY: the extra names are alternatives; the primary stays the one name the probe and the cut-over use. HOW: take the certificate's domain_name from the descriptor's index_hostname.name."
  }

  assert {
    condition = toset(aws_cloudfront_distribution.index.aliases) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the names the edge answers on are not the names the descriptor lists. WHY: the apex the operator added must answer search and the health check like every other listed name. HOW: build the distribution's aliases from the descriptor's index_hostname and index_extra_hostnames, in that order."
  }

  assert {
    condition = toset(concat(
      [aws_acm_certificate.index.domain_name],
      tolist(aws_acm_certificate.index.subject_alternative_names),
      )) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the certificate does not cover exactly the names the descriptor lists. WHY: the apex is served over TLS by the same one certificate the distribution takes. HOW: set domain_name to the primary and subject_alternative_names to the extra names, with nothing else."
  }

  assert {
    condition = toset(keys(try(output.index_dns_by_hand, { index_dns_by_hand_is_missing = "" }))) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) == null
    ])
    error_message = "WHAT: the names the operator must add at their own DNS provider are not the names that have no zone here. WHY: an operator who keeps DNS elsewhere needs every one of those names printed, and expects no entry for a name this deployment already serves records for. HOW: key index_dns_by_hand by each listed name whose route53_zone_id is absent or null."
  }
  assert {
    condition     = toset(keys(aws_route53_record.index_validation)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the record that proves the name to the certificate authority is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the certificate never issues for that name, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition     = toset(keys(aws_route53_record.index_alias_a)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the address record pointing the name at the edge is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the name does not resolve to the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition     = toset(keys(aws_route53_record.index_alias_aaaa)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the sixth-version address record for the name is made for a different set of names than those in a hosted zone this deployment controls. WHY: a visitor on a sixth-version-only network would not reach the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }
}

run "names_in_a_zone_the_operator_controls_need_no_record_added_by_hand" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/all_names_zoned.json"
    phase           = "cutover"
  }

  assert {
    condition     = toset(keys(try(output.index_dns_by_hand, { index_dns_by_hand_is_missing = "" }))) == toset([])
    error_message = "WHAT: a name with a zone here was still printed for the operator to add by hand. WHY: a name whose zone this deployment holds gets its records made here; printing it tells the operator to do work twice. HOW: leave every name with a route53_zone_id out of index_dns_by_hand."
  }

  assert {
    condition = toset(aws_cloudfront_distribution.index.aliases) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the names the edge answers on are not the names the descriptor lists. WHY: where DNS lives never changes which names the index serves. HOW: build the distribution's aliases from the descriptor's names, whatever their route53_zone_id."
  }
  assert {
    condition     = toset(keys(aws_route53_record.index_validation)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the record that proves the name to the certificate authority is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the certificate never issues for that name, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition     = toset(keys(aws_route53_record.index_alias_a)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the address record pointing the name at the edge is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the name does not resolve to the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition     = toset(keys(aws_route53_record.index_alias_aaaa)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the sixth-version address record for the name is made for a different set of names than those in a hosted zone this deployment controls. WHY: a visitor on a sixth-version-only network would not reach the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }
}

run "only_the_name_outside_a_zone_is_printed_for_the_operator_to_add" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/primary_by_hand_apex_zoned.json"
  }

  assert {
    condition = toset(keys(try(output.index_dns_by_hand, { index_dns_by_hand_is_missing = "" }))) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) == null
    ])
    error_message = "WHAT: the printed records do not match the names that have no zone here. WHY: an operator who keeps one name elsewhere and moved another into a zone must see exactly the first one to add. HOW: key index_dns_by_hand by each listed name whose route53_zone_id is absent or null, and by no other name."
  }

  assert {
    condition = toset(concat(
      [aws_acm_certificate.index.domain_name],
      tolist(aws_acm_certificate.index.subject_alternative_names),
      )) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the certificate does not cover exactly the names the descriptor lists. WHY: one certificate covers the mixed set, so both names answer over TLS once their records exist. HOW: set domain_name to the primary and subject_alternative_names to the extra names, with nothing else."
  }
  assert {
    condition     = toset(keys(aws_route53_record.index_validation)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the record that proves the name to the certificate authority is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the certificate never issues for that name, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition     = toset(keys(aws_route53_record.index_alias_a)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the address record pointing the name at the edge is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the name does not resolve to the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition     = toset(keys(aws_route53_record.index_alias_aaaa)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the sixth-version address record for the name is made for a different set of names than those in a hosted zone this deployment controls. WHY: a visitor on a sixth-version-only network would not reach the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }
}
