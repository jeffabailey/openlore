# A region the edge cannot take a certificate from is not planned at all (L3).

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

run "planning_refuses_a_region_that_cannot_hold_the_edge_certificate" {
  command = plan

  variables {
    descriptor_file = "tests/fixtures/wrong_region.json"
  }

  expect_failures = [output.index_rule_us_east_1]
}
