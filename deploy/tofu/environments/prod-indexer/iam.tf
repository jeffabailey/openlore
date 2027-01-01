# One role per function, exact object ARNs, no managed policy: AWSLambdaBasicExecutionRole grants
# logs:CreateLogGroup on *.

locals {
  index_object_arn       = "${aws_s3_bucket.index.arn}/${local.index_key}"
  last_pass_object_arn   = "${aws_s3_bucket.index.arn}/${local.last_pass_key}"
  write_probe_object_arn = "${aws_s3_bucket.index.arn}/${local.write_probe_key}"

  github_token_parameter_arn = "arn:aws:ssm:${local.region}:${local.account_id}:parameter${local.github_token_parameter}"

  # The prod group is granted only at cut-over, so during the trial no function can write into
  # the group A1-A3 read.
  lambda_log_arns = concat(
    ["arn:aws:logs:${local.region}:${local.account_id}:log-group:${aws_cloudwatch_log_group.lambda.name}:*"],
    var.phase == "cutover" ? ["arn:aws:logs:${local.region}:${local.account_id}:log-group:${local.prod_outputs.indexer_log_group}:*"] : [],
  )
}

data "aws_iam_policy_document" "lambda_trust" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["lambda.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [local.account_id]
    }
  }
}

data "aws_iam_policy_document" "scheduler_trust" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["scheduler.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [local.account_id]
    }

    # Scheduler assumes the role with the schedule GROUP's ARN as aws:SourceArn, not the
    # schedule's: a schedule/<group>/* pattern makes CreateSchedule refuse the role.
    condition {
      test     = "ArnLike"
      variable = "aws:SourceArn"
      values   = [aws_scheduler_schedule_group.indexer.arn]
    }
  }
}

# What every function needs. Without ListBucket a missing object is 403, not 404, and D-STZ-13's
# empty start would refuse instead.
data "aws_iam_policy_document" "every_function" {
  statement {
    sid       = "TellMissingFromForbidden"
    actions   = ["s3:ListBucket"]
    resources = [aws_s3_bucket.index.arn]

    condition {
      test     = "StringLike"
      variable = "s3:prefix"
      values   = ["index/*"]
    }
  }

  statement {
    sid       = "WriteLogs"
    actions   = ["logs:CreateLogStream", "logs:PutLogEvents"]
    resources = local.lambda_log_arns
  }
}

data "aws_iam_policy_document" "search" {
  source_policy_documents = [data.aws_iam_policy_document.every_function.json]

  # HEAD needs s3:GetObject; there is no HeadObject action.
  statement {
    sid       = "ReadIndex"
    actions   = ["s3:GetObject"]
    resources = [local.index_object_arn]
  }
}

data "aws_iam_policy_document" "pass" {
  source_policy_documents = [data.aws_iam_policy_document.every_function.json]

  statement {
    sid       = "ReadIndex"
    actions   = ["s3:GetObject"]
    resources = [local.index_object_arn]
  }

  # The two publish statements: an unconditional overwrite of the index is denied by IAM too.
  statement {
    sid       = "PublishOverTheVersionRead"
    actions   = ["s3:PutObject"]
    resources = [local.index_object_arn]

    condition {
      test     = "Null"
      variable = "s3:if-match"
      values   = ["false"]
    }
  }

  statement {
    sid       = "PublishTheFirstIndex"
    actions   = ["s3:PutObject"]
    resources = [local.index_object_arn]

    condition {
      test     = "Null"
      variable = "s3:if-none-match"
      values   = ["false"]
    }
  }

  statement {
    sid       = "WritePassRecord"
    actions   = ["s3:PutObject"]
    resources = [local.last_pass_object_arn]
  }

  statement {
    sid       = "CheckWritesAreConditional"
    actions   = ["s3:PutObject"]
    resources = [local.write_probe_object_arn]

    condition {
      test     = "Null"
      variable = "s3:if-none-match"
      values   = ["false"]
    }
  }

  statement {
    sid       = "ReadDidList"
    actions   = ["ssm:GetParameter"]
    resources = ["arn:aws:ssm:${local.region}:${local.account_id}:parameter${local.prod_outputs.indexer_repo_dids_parameter}"]
  }

  # The public-repo gate (ADR-016 D9). The pass reads the token at the start of every pass.
  statement {
    sid       = "ReadGithubToken"
    actions   = ["ssm:GetParameter"]
    resources = [local.github_token_parameter_arn]
  }

  # The token is under the AWS managed key aws/ssm, whose own key policy should already let an
  # account principal decrypt through SSM. This says it here too, for this one parameter. The key
  # id is not known before the first SecureString exists, so the conditions do the narrowing.
  statement {
    sid       = "DecryptGithubToken"
    actions   = ["kms:Decrypt"]
    resources = ["arn:aws:kms:${local.region}:${local.account_id}:key/*"]

    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["ssm.${local.region}.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "kms:EncryptionContext:PARAMETER_ARN"
      values   = [local.github_token_parameter_arn]
    }
  }

  # After a pass that deleted a claim, the older versions of the index go too, or a deleted claim
  # stays in them. The listing sends the index key as its prefix. Deleting by version id needs
  # DeleteObjectVersion only: no s3:DeleteObject, so the pass cannot put a delete marker on it.
  statement {
    sid       = "ListIndexVersions"
    actions   = ["s3:ListBucketVersions"]
    resources = [aws_s3_bucket.index.arn]

    condition {
      test     = "StringEquals"
      variable = "s3:prefix"
      values   = [local.index_key]
    }
  }

  statement {
    sid       = "DeleteOlderIndexVersions"
    actions   = ["s3:DeleteObjectVersion"]
    resources = [local.index_object_arn]
  }
}

data "aws_iam_policy_document" "probe" {
  source_policy_documents = [data.aws_iam_policy_document.every_function.json]

  # The probe's init read probe HEADs the index object (D-STZ-39), and HEAD needs s3:GetObject.
  # Without it the HEAD is 403 once an index exists, so every cold start refused (2026-12-07).
  statement {
    sid       = "HeadIndex"
    actions   = ["s3:GetObject"]
    resources = [local.index_object_arn]
  }

  statement {
    sid       = "ReadPassRecord"
    actions   = ["s3:GetObject"]
    resources = [local.last_pass_object_arn]
  }
}

data "aws_iam_policy_document" "scheduler" {
  statement {
    sid       = "StartLiveAliases"
    actions   = ["lambda:InvokeFunction"]
    resources = [aws_lambda_alias.pass_live.arn, aws_lambda_alias.probe_live.arn]
  }
}

resource "aws_iam_role" "search" {
  name               = "openlore-indexer-search"
  assume_role_policy = data.aws_iam_policy_document.lambda_trust.json
}

resource "aws_iam_role_policy" "search" {
  name   = "openlore-indexer-search"
  role   = aws_iam_role.search.id
  policy = data.aws_iam_policy_document.search.json
}

resource "aws_iam_role" "pass" {
  name               = "openlore-indexer-pass"
  assume_role_policy = data.aws_iam_policy_document.lambda_trust.json
}

resource "aws_iam_role_policy" "pass" {
  name   = "openlore-indexer-pass"
  role   = aws_iam_role.pass.id
  policy = data.aws_iam_policy_document.pass.json
}

resource "aws_iam_role" "probe" {
  name               = "openlore-indexer-probe"
  assume_role_policy = data.aws_iam_policy_document.lambda_trust.json
}

resource "aws_iam_role_policy" "probe" {
  name   = "openlore-indexer-probe"
  role   = aws_iam_role.probe.id
  policy = data.aws_iam_policy_document.probe.json
}

resource "aws_iam_role" "scheduler" {
  name               = "openlore-indexer-scheduler"
  assume_role_policy = data.aws_iam_policy_document.scheduler_trust.json
}

resource "aws_iam_role_policy" "scheduler" {
  name   = "openlore-indexer-scheduler"
  role   = aws_iam_role.scheduler.id
  policy = data.aws_iam_policy_document.scheduler.json
}
