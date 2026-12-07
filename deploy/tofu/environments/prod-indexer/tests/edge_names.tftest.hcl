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
