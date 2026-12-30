//! `strayauth replay --ledger-file`: the built program with a saved ledger and no server.

#[path = "support/ledger.rs"]
#[allow(dead_code)] // `answer` serves RPC requests, and these tests have no server.
mod ledger;

use ledger::saved;
use soroban_sdk::{
    testutils::Address as _,
    xdr::{
        HostFunction, InvokeHostFunctionOp, Limits, Memo, MuxedAccount, Operation, OperationBody,
        Preconditions, SequenceNumber, Transaction, TransactionEnvelope, TransactionExt,
        TransactionV1Envelope, Uint256, VecM, WriteXdr,
    },
    Address,
};
use std::{path::PathBuf, process::Command};
use strayauth::Call;

/// A transaction with this call and no entries, as it is before a simulation.
fn transaction(call: &Call) -> String {
    let operation = Operation {
        source_account: None,
        body: OperationBody::InvokeHostFunction(InvokeHostFunctionOp {
            host_function: HostFunction::InvokeContract(call.as_xdr().clone()),
            auth: VecM::default(),
        }),
    };
    TransactionEnvelope::Tx(TransactionV1Envelope {
        tx: Transaction {
            source_account: MuxedAccount::Ed25519(Uint256([1; 32])),
            fee: 100,
            seq_num: SequenceNumber(1),
            cond: Preconditions::None,
            memo: Memo::None,
            operations: vec![operation].try_into().unwrap(),
            ext: TransactionExt::V0,
        },
        signatures: VecM::default(),
    })
    .to_xdr_base64(Limits::none())
    .unwrap()
}

/// A path in the temporary folder that no other test uses.
fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("strayauth-{}-{name}", std::process::id()))
}

/// Exit code, standard output and standard error.
fn strayauth(args: &[&str], tx: &str) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_strayauth"))
        .args(args)
        .args(["--tx", tx])
        // Set for another program. With a file it must not matter, and nothing may be asked of it.
        .env("STELLAR_RPC_URL", "http://127.0.0.1:9")
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}

#[test]
fn a_saved_ledger_is_replayed_without_a_server() {
    let saved = saved(Address::generate);
    let file = path("ledger.json");
    saved.ledger.write_file(&file).unwrap();
    let tx = transaction(&saved.deposit);
    let (code, report, errors) =
        strayauth(&["replay", "--ledger-file", file.to_str().unwrap()], &tx);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(code, Some(1), "{report}{errors}");
    assert!(report.contains("  DETACHED "), "{report}");
    assert!(report.contains(".transfer; anyone holding it"), "{report}");
    assert_eq!(errors, "");
}

#[test]
fn a_file_that_is_not_a_ledger_ends_with_two() {
    let saved = saved(Address::generate);
    let tx = transaction(&saved.deposit);
    let file = path("broken.json");
    std::fs::write(&file, "{ \"protocol_version\": ").unwrap();
    let (code, report, errors) =
        strayauth(&["replay", "--ledger-file", file.to_str().unwrap()], &tx);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(code, Some(2), "{report}{errors}");
    assert_eq!(report, "");
    assert!(errors.starts_with("error: cannot read "), "{errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}

#[test]
fn a_missing_file_ends_with_two() {
    let saved = saved(Address::generate);
    let tx = transaction(&saved.deposit);
    let file = path("nowhere.json");
    let (code, report, errors) =
        strayauth(&["replay", "--ledger-file", file.to_str().unwrap()], &tx);
    assert_eq!(code, Some(2), "{report}{errors}");
    assert!(errors.contains("nowhere.json"), "{errors}");
    assert!(!errors.contains("panicked"), "{errors}");
}

#[test]
fn a_file_and_a_server_together_are_refused() {
    let saved = saved(Address::generate);
    let tx = transaction(&saved.deposit);
    let args = [
        "replay",
        "--ledger-file",
        "ledger.json",
        "--rpc-url",
        "http://127.0.0.1:9",
    ];
    let (code, report, errors) = strayauth(&args, &tx);
    assert_eq!(code, Some(2), "{report}{errors}");
    assert!(errors.contains("cannot be used with"), "{errors}");
}

#[test]
fn without_a_file_or_a_server_it_says_what_to_pass() {
    let saved = saved(Address::generate);
    let output = Command::new(env!("CARGO_BIN_EXE_strayauth"))
        .args(["replay", "--tx", &transaction(&saved.deposit)])
        .env_remove("STELLAR_RPC_URL")
        .output()
        .unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(errors.contains("--rpc-url or --ledger-file"), "{errors}");
}
