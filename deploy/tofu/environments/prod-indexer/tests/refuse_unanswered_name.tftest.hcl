# A name the certificate gave no DNS validation record for is refused before any .invalid stand-in
# reaches DNS or the by-hand output.

mock_provider "aws" {
  mock_data "aws_iam_policy_document" {
    defaults = {
      json = "{\"Version\":\"2012-10-17\",\"Statement\":[]}"
    }
  }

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

  # Only index.example.test gets a validation answer; example.test is omitted on purpose so the
  # root's stand-in is hit for example.test in both runs below.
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
      ]
    }
  }
}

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

run "planning_refuses_a_by_hand_name_with_no_validation_answer" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/primary_and_apex_by_hand.json"
  }

  expect_failures = [output.index_dns_by_hand]
}

run "planning_refuses_a_zoned_name_with_no_validation_answer" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/primary_by_hand_apex_zoned.json"
  }

  expect_failures = [aws_route53_record.index_validation]
}
