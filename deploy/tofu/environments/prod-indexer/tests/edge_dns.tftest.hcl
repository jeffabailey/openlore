# Where each name's DNS comes from: the records this deployment makes in its own hosted zones,
# and the records it prints for the operator to add at their own provider (L2).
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

  # What ACM answers for a DNS-validated name: the record it asks for, one per name on the
  # certificate. Every name any fixture in this file lists is here, so the root reads a real
  # answer for each of them and needs no stand-in of its own. These are the fake authority's
  # words, not an expected result: no assertion reads them.
  mock_resource "aws_acm_certificate" {
    defaults = {
      arn = "arn:aws:acm:us-east-1:091153021562:certificate/11111111-1111-1111-1111-111111111111"
      domain_validation_options = [
        {
          domain_name           = "index.example.test"
          resource_record_name  = "_acme-challenge.index.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "example.test"
          resource_record_name  = "_acme-challenge.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name1.example.test"
          resource_record_name  = "_acme-challenge.name1.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name2.example.test"
          resource_record_name  = "_acme-challenge.name2.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name3.example.test"
          resource_record_name  = "_acme-challenge.name3.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name4.example.test"
          resource_record_name  = "_acme-challenge.name4.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name5.example.test"
          resource_record_name  = "_acme-challenge.name5.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name6.example.test"
          resource_record_name  = "_acme-challenge.name6.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name7.example.test"
          resource_record_name  = "_acme-challenge.name7.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
        {
          domain_name           = "name8.example.test"
          resource_record_name  = "_acme-challenge.name8.example.test"
          resource_record_type  = "CNAME"
          resource_record_value = "fixture.acm-validations.aws"
        },
      ]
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

run "the_index_is_served_under_the_operators_own_name_and_the_bare_apex" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/primary_and_apex_by_hand.json"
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
    condition = toset(keys(try(output.index_dns_by_hand, { index_dns_by_hand_is_missing = "" }))) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) == null
    ])
    error_message = "WHAT: the names the operator must add at their own DNS provider are not the names that have no zone here. WHY: an operator who keeps DNS elsewhere needs every one of those names printed, and expects no entry for a name this deployment already serves records for. HOW: key index_dns_by_hand by each listed name whose route53_zone_id is absent or null."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_validation)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the record that proves the name to the certificate authority is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the certificate never issues for that name, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_alias_a)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_and_apex_by_hand.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the address record pointing the name at the edge is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the name does not resolve to the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_alias_aaaa)) == toset([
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
    condition = toset(aws_cloudfront_distribution.index.aliases) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name
    ])
    error_message = "WHAT: the names the edge answers on are not the names the descriptor lists. WHY: where DNS lives never changes which names the index serves. HOW: build the distribution's aliases from the descriptor's names, whatever their route53_zone_id."
  }

  assert {
    condition     = toset(keys(try(output.index_dns_by_hand, { index_dns_by_hand_is_missing = "" }))) == toset([])
    error_message = "WHAT: a name with a zone here was still printed for the operator to add by hand. WHY: a name whose zone this deployment holds gets its records made here; printing it tells the operator to do work twice. HOW: leave every name with a route53_zone_id out of index_dns_by_hand."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_validation)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the record that proves the name to the certificate authority is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the certificate never issues for that name, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_alias_a)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/all_names_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/all_names_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the address record pointing the name at the edge is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the name does not resolve to the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_alias_aaaa)) == toset([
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
    condition = toset(keys(try(output.index_dns_by_hand, { index_dns_by_hand_is_missing = "" }))) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) == null
    ])
    error_message = "WHAT: the printed records do not match the names that have no zone here. WHY: an operator who keeps one name elsewhere and moved another into a zone must see exactly the first one to add. HOW: key index_dns_by_hand by each listed name whose route53_zone_id is absent or null, and by no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_validation)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the record that proves the name to the certificate authority is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the certificate never issues for that name, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_alias_a)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the address record pointing the name at the edge is made for a different set of names than those in a hosted zone this deployment controls. WHY: without it the name does not resolve to the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }

  assert {
    condition = toset(keys(aws_route53_record.index_alias_aaaa)) == toset([
      for listed in concat(
        [jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_hostname],
        try(jsondecode(file("tests/fixtures/primary_by_hand_apex_zoned.json")).index_extra_hostnames, []),
      ) : listed.name if try(listed.route53_zone_id, null) != null
    ])
    error_message = "WHAT: the sixth-version address record for the name is made for a different set of names than those in a hosted zone this deployment controls. WHY: a visitor on a sixth-version-only network would not reach the index, and a name the operator keeps at their own provider must get no record from here at all. HOW: make this record for each listed name that has a route53_zone_id, keyed by the name, and for no other name."
  }
}
