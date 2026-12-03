use super::*;

/// The module `lambda_no_publish_is_read_only` reads.
const LAMBDA_NO_PUBLISH_MODULE: &str = "crates/openlore-indexer-lambda/src/no_publish.rs";

/// The port the no-publish arm must hold.
const LAMBDA_NO_PUBLISH_READ_PORT: &str = "IndexObjectReadPort";

/// What would give the no-publish arm a path to a write.
const LAMBDA_NO_PUBLISH_WRITE_TOKENS: &[&str] = &[
    "IndexObjectWritePort",
    "publish_if_match",
    "put_last_pass",
    "PassDriven",
];

/// Pure rule over the no-publish module: every non-comment line of its production
/// part naming a write capability, plus a finding when no such line names the
/// read port.
pub fn classify_lambda_no_publish_read_only(source: &str) -> Vec<String> {
    let production = production_part(source);
    let names_the_read_port =
        !classify_forbidden_tokens(production, &[LAMBDA_NO_PUBLISH_READ_PORT]).is_empty();
    let missing_read_port =
        (!names_the_read_port).then(|| format!("does not name `{LAMBDA_NO_PUBLISH_READ_PORT}`"));
    classify_forbidden_tokens(production, LAMBDA_NO_PUBLISH_WRITE_TOKENS)
        .into_iter()
        .chain(missing_read_port)
        .collect()
}

/// `lambda_no_publish_is_read_only` (D-STZ-44): the no-publish module refuses
/// `IndexObjectWritePort`, `publish_if_match`, `put_last_pass` and `PassDriven`,
/// and must name `IndexObjectReadPort`, so it cannot pass vacuously. A missing
/// module is itself a finding.
pub fn scan_lambda_no_publish_is_read_only(workspace_root: &Path) -> anyhow::Result<Vec<String>> {
    const RULE: &str = "lambda_no_publish_is_read_only";
    let module = workspace_root.join(LAMBDA_NO_PUBLISH_MODULE);
    let source = match std::fs::read_to_string(&module) {
        Ok(source) => source,
        Err(unread) => {
            return Ok(vec![format!(
                "{RULE}: {LAMBDA_NO_PUBLISH_MODULE}: not read: {unread} — \
                 the rule would pass vacuously (D-STZ-44)"
            )])
        }
    };
    Ok(classify_lambda_no_publish_read_only(&source)
        .into_iter()
        .map(|finding| {
            format!(
                "{RULE}: {LAMBDA_NO_PUBLISH_MODULE}: {finding} — \
                 the no-publish arm holds the read port only (D-STZ-44)"
            )
        })
        .collect())
}

#[cfg(test)]
mod search_handler_read_only_tests {
    use super::*;

    // bypass: one fixed source; a port only a comment names is not held.
    #[test]
    fn a_no_publish_module_that_only_mentions_the_read_port_is_refused() {
        let findings =
            classify_lambda_no_publish_read_only("// IndexObjectReadPort\nfn run() {}\n");
        assert_eq!(
            findings,
            vec!["does not name `IndexObjectReadPort`".to_string()]
        );
    }
}
