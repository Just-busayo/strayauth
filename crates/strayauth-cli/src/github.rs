//! Findings as annotations, which GitHub shows on the page of a pull request.
//!
//! GitHub reads commands from every line that a job prints. Names and errors come from the transaction,
//! from contracts and from the server, so none of them may begin a line of its own.

use crate::{entries, entries::Attached};
use strayauth::{Report, Verdict};

/// One annotation for each finding of `strayauth replay` that keeps the exit code from being 0.
pub fn replay(report: &Report, allow: &[&str]) -> String {
    let findings = report.unexpected(allow).chain(report.skipped());
    let annotation = |finding: &strayauth::Finding| {
        let title = match finding.verdict {
            Verdict::Skipped(_) => "Authorization not checked",
            _ => "Stray authorization",
        };
        error(title, finding.to_string().trim())
    };
    findings.map(annotation).collect()
}

/// One annotation for each exposed entry, which are the findings of `strayauth entries`.
pub fn entries(attached: &[Attached]) -> String {
    let exposed = attached.iter().filter(|entry| entry.is_exposed());
    let annotation = |entry: &Attached| {
        let root = match &entry.root {
            Some(call) => format!("{}.{}", call.as_xdr().contract_address, call.function()),
            None => "a contract creation".to_string(),
        };
        let what = entries::describe(entry);
        error(
            "Stray authorization",
            &format!("{} signs {root}; {what}", entry.authorizer),
        )
    };
    exposed.map(annotation).collect()
}

/// The titles are fixed texts. One from outside would need `:` and `,` escaped as well.
fn error(title: &'static str, message: &str) -> String {
    format!("::error title={title}::{}\n", escape(message))
}

/// GitHub turns these back into the characters, after it has split the output into lines.
fn escape(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// A message for standard error on one line. `##[` is an older way to begin a command, which GitHub also
/// accepts in the middle of a line.
pub fn plain(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace("##[", "## [")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::tests::args;
    use soroban_sdk::xdr::{SorobanAuthorizedFunction, SorobanAuthorizedInvocation, VecM};
    use strayauth::{Call, Entry, Finding, Skip, Tie};

    const EVIL: &str = "a\r\n::error::100%";

    fn finding(function: &str, verdict: Verdict) -> Finding {
        Finding {
            entry: Entry {
                authorizer: args(5, "x").contract_address,
                invocation: SorobanAuthorizedInvocation {
                    function: SorobanAuthorizedFunction::ContractFn(args(9, function)),
                    sub_invocations: VecM::default(),
                },
            },
            verdict,
            after: vec![],
            watched: vec![],
            differences: vec![],
            call_still_works: None,
        }
    }

    fn report(findings: Vec<Finding>) -> Report {
        let call = Call::from(args(9, "deposit"));
        Report { call, findings }
    }

    #[test]
    fn only_findings_that_affect_the_exit_code_get_an_annotation() {
        let report = report(vec![
            finding("deposit", Verdict::Tied),
            finding("approve", Verdict::Refused("no".to_string())),
            finding("burn", Verdict::Covered),
            finding("claim", Verdict::Detached),
            finding("transfer", Verdict::Detached),
            finding("claim", Verdict::Broken(vec!["backed".to_string()])),
            finding("create", Verdict::Skipped(Skip::Creation)),
        ]);
        let text = replay(&report, &["claim"]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        // `--allow` accepts a part that comes loose, and never one that breaks an invariant.
        for (line, title, words) in [
            (lines[0], "Stray authorization", ".transfer; anyone"),
            (lines[1], "Stray authorization", ".claim; submitted alone"),
            (lines[2], "Authorization not checked", ".create: the entry"),
        ] {
            assert!(line.starts_with(&format!("::error title={title}::")));
            assert!(line.contains(words), "{line}");
        }
        assert_eq!(replay(&report, &["claim", "transfer"]).lines().count(), 2);
    }

    #[test]
    fn a_line_break_in_a_name_or_an_error_does_not_begin_another_command() {
        let skip = Verdict::Skipped(Skip::Panicked(EVIL.to_string()));
        let broken = Verdict::Broken(vec![EVIL.to_string()]);
        let findings = vec![
            finding(EVIL, Verdict::Detached),
            finding("f", broken),
            finding("f", skip),
        ];
        let exposed = Attached {
            authorizer: args(5, "x").contract_address,
            by_source: false,
            tie: Tie::Stray,
            root: Some(Call::from(args(9, EVIL))),
            expires: Some(1),
        };
        let replayed = replay(&report(findings), &[]);
        for (text, count) in [(replayed, 3), (entries(&[exposed]), 1)] {
            assert_eq!(text.split(['\r', '\n']).count(), count + 1, "{text}");
            assert_eq!(text.matches("a%0D%0A::error::100%25").count(), count);
        }
    }

    #[test]
    fn an_error_message_has_no_command() {
        assert_eq!(plain(EVIL), "a  ::error::100%");
        assert_eq!(plain("a ##[error]b"), "a ## [error]b");
    }
}
