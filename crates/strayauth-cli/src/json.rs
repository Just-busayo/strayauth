//! Machine-readable reports. The format is described in docs/reference/json.md.

use crate::{entries::Attached, tx::ContractTx};
use serde_json::{json, Value};
use soroban_sdk::xdr::{Limits, ScAddress, WriteXdr};
use strayauth::{Call, Difference, Finding, Kind, Report, Tie, Verdict};

/// Raised when a field is removed or changes meaning. Adding a field does not raise it.
const VERSION: u32 = 1;

fn address(address: &ScAddress) -> String {
    address.to_string()
}

fn call(call: &Call) -> Value {
    let args = call.as_xdr().args.iter().map(|arg| {
        arg.to_xdr_base64(Limits::none())
            .expect("a value read from XDR can be written again")
    });
    json!({
        "contract": address(&call.as_xdr().contract_address),
        "function": call.function(),
        "args": args.collect::<Vec<_>>(),
    })
}

/// The report of `strayauth replay`.
pub fn replay(tx: &ContractTx, report: &Report, allow: &[&str]) -> Value {
    json!({
        "version": VERSION,
        "call": call(&report.call),
        "source": address(&tx.source),
        "findings": report
            .findings
            .iter()
            .map(|f| finding(f, allow))
            .collect::<Vec<_>>(),
    })
}

fn finding(finding: &Finding, allow: &[&str]) -> Value {
    let (verdict, reason) = match &finding.verdict {
        Verdict::Tied => ("tied", None),
        Verdict::Covered => ("covered", None),
        Verdict::Refused(why) => ("refused", Some(why.clone())),
        Verdict::Detached => ("detached", None),
        Verdict::Broken(names) => ("broken", Some(names.join(", "))),
        Verdict::Skipped(why) => ("skipped", Some(why.to_string())),
    };
    json!({
        "authorizer": address(&finding.entry.authorizer),
        "root": finding.entry.root().as_ref().map(call),
        "verdict": verdict,
        "accepted": finding.is_accepted(allow),
        "reason": reason,
        "after": finding.after,
        "differences": finding.differences.iter().map(difference).collect::<Vec<_>>(),
        "callStillWorks": finding.call_still_works,
    })
}

/// Numbers are strings, because they can be larger than a JavaScript number holds exactly.
fn difference(difference: &Difference) -> Value {
    let kind = match difference.kind {
        Kind::Missing => "missing",
        Kind::Extra => "extra",
        Kind::Changed => "changed",
    };
    let numbers = difference.numbers.as_ref();
    json!({
        "kind": kind,
        "entry": difference.entry(),
        "before": numbers.and_then(|n| n.before.as_ref()),
        "intended": numbers.and_then(|n| n.intended.as_ref()),
        "detached": numbers.and_then(|n| n.detached.as_ref()),
    })
}

/// The report of `strayauth entries`.
pub fn entries(tx: &ContractTx, attached: &[Attached]) -> Value {
    let entry = |entry: &Attached| {
        json!({
            "authorizer": address(&entry.authorizer),
            "root": entry.root.as_ref().map(call),
            "expires": entry.expires,
            "coveredBySource": entry.by_source,
            "tie": match entry.tie {
                Tie::Tied => "tied",
                Tie::Stray => "stray",
                Tie::Creation => "creation",
            },
            "exposed": entry.is_exposed(),
        })
    };
    json!({
        "version": VERSION,
        "call": call(&tx.call),
        "source": address(&tx.source),
        "entries": attached.iter().map(entry).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::xdr::{Hash, LedgerKey, LedgerKeyContractCode};
    use strayauth::Numbers;

    fn fields(numbers: Option<Numbers>) -> [Value; 3] {
        let key = LedgerKey::ContractCode(LedgerKeyContractCode {
            hash: Hash([0; 32]),
        });
        let kind = Kind::Changed;
        let json = difference(&Difference { key, kind, numbers });
        ["before", "intended", "detached"].map(|name| json.get(name).unwrap().clone())
    }

    #[test]
    fn numbers_are_strings_and_null_means_no_entry() {
        // One more than the largest whole number that JavaScript counts to without gaps.
        let large = "9007199254740993";
        let numbers = Numbers {
            before: None,
            intended: Some(large.to_string()),
            detached: Some("0".to_string()),
        };
        assert_eq!(
            fields(Some(numbers)),
            [Value::Null, json!(large), json!("0")]
        );
    }

    #[test]
    fn all_three_are_null_for_other_values() {
        assert_eq!(fields(None), [Value::Null, Value::Null, Value::Null]);
    }

    #[test]
    fn accepted_is_true_only_for_allowed_unbroken_detached_findings() {
        use crate::tx::tests::args;
        use soroban_sdk::xdr::{SorobanAuthorizedFunction, SorobanAuthorizedInvocation, VecM};
        use strayauth::Entry;

        let make = |function: &str, verdict: Verdict| Finding {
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
        };
        let tx = ContractTx {
            call: Call::from(args(9, "deposit")),
            source: args(1, "src").contract_address,
            auth: vec![],
        };
        let report = Report {
            call: tx.call.clone(),
            findings: vec![
                make("transfer", Verdict::Detached),
                make("transfer", Verdict::Broken(vec!["backed".to_string()])),
                make("approve", Verdict::Detached),
            ],
        };
        let out = replay(&tx, &report, &["transfer"]);
        assert_eq!(out["findings"][0]["verdict"], "detached");
        assert_eq!(out["findings"][0]["accepted"], true);
        assert_eq!(out["findings"][1]["verdict"], "broken");
        assert_eq!(out["findings"][1]["accepted"], false);
        assert_eq!(out["findings"][2]["verdict"], "detached");
        assert_eq!(out["findings"][2]["accepted"], false);
    }
}
