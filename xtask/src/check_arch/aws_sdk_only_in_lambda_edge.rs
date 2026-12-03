// -----------------------------------------------------------------------------
// AWS boundary rule — `aws_sdk_only_in_lambda_edge` (D-STZ-3 / ADR-023 / P-2)
// -----------------------------------------------------------------------------
//
// The AWS SDK and the Lambda runtime live at one edge: the Lambda root and its
// adapter. No other member may reach them, dev edges included, so the self-host
// binary and the CLI cannot link them by accident.

use super::*;

/// Crate-name prefixes of the AWS SDK and the Lambda runtime.
const AWS_EDGE_PREFIXES: &[&str] = &["aws-", "lambda_", "lambda-"];

/// Pure dep-graph check: one [`Violation`] for each `aws-*` or `lambda_*` crate a
/// member outside the Lambda edge reaches. Empty vec = compliant.
pub fn check_aws_sdk_only_in_lambda_edge(workspace: &Workspace) -> Vec<Violation> {
    workspace
        .members
        .iter()
        .filter(|member| !AWS_EDGE_MEMBERS.contains(&member.as_str()))
        .flat_map(|member| {
            workspace
                .transitive_deps(member)
                .into_iter()
                .filter(|dep| AWS_EDGE_PREFIXES.iter().any(|p| dep.starts_with(p)))
                .map(|dep| Violation {
                    package: member.clone(),
                    forbidden: dep,
                    rule: "aws_sdk_only_in_lambda_edge: only openlore-indexer-lambda and \
                           adapter-s3-index-object may reach aws-* or lambda_* crates \
                           (D-STZ-3 / ADR-023)",
                })
        })
        .collect()
}

#[cfg(test)]
mod review_app_rule_tests {
    use super::*;
    use crate::check_arch::root_shape_test_support::*;

    /// `aws_sdk_only_in_lambda_edge`: a transitive edge is enough, from any
    /// member, and the rule is part of `check_workspace`.
    #[test]
    fn a_member_outside_the_lambda_edge_reaching_aws_or_lambda_is_a_violation() {
        let sdk_crates = [
            "aws-config",
            "aws-sdk-s3",
            "lambda_runtime",
            "lambda-extension",
        ];
        for member in ["cli", "openlore-indexer", "ports"] {
            for sdk in sdk_crates {
                let v = check_workspace(&ws(&[
                    (member, &["shared"]),
                    ("shared", std::slice::from_ref(&sdk)),
                ]));
                assert!(
                    v.iter().any(|x| x.package == member
                        && x.forbidden == sdk
                        && x.rule.starts_with("aws_sdk_only_in_lambda_edge")),
                    "{member} {sdk}: {v:?}"
                );
            }
        }
    }

    #[test]
    fn the_lambda_root_and_its_adapter_may_reach_aws_and_lambda() {
        let edge = ws(&[
            (
                INDEXER_LAMBDA_ROOT,
                &[INDEXER_LAMBDA_ADAPTER, "lambda_runtime"],
            ),
            (INDEXER_LAMBDA_ADAPTER, &["aws-config"]),
        ]);
        assert_eq!(check_aws_sdk_only_in_lambda_edge(&edge), Vec::new());
    }
}
