# Guarantees

What you can rely on, and the test that fails when it stops being true. Everything here is in 0.1.1 unless it says
"not released yet". [Limitations](limitations.md) says what is *not* guaranteed.

Run one by its name, for example:

```sh
cargo test -p strayauth a_stray_creation_is_skipped
```

## A clean result is never a guess

1. **A stray entry that goes through alone is reported.** The replay really happens in the Soroban host.
   `the_loose_vault_transfer_goes_through_alone` in [`replay.rs`](../crates/strayauth/tests/replay.rs)
2. **What could not be replayed is never called clean.** This covers contract creations, and replays that use up
   their budget. `a_stray_creation_is_skipped_and_not_called_clean` in [`creation.rs`](../crates/strayauth/tests/creation.rs),
   `a_replay_that_never_ends_is_not_called_refused` in [`adversarial.rs`](../crates/strayauth/tests/adversarial.rs).
   The program ends with exit code 2 in that case. **No test yet** checks that exit code.
3. **Signatures are checked for real.** A call that works only when everything is granted ends in an error.
   `a_treasury_that_forgets_to_authorize_its_transfer_is_refused` in [`enforce.rs`](../crates/strayauth/tests/enforce.rs)
4. **A setup that differs between runs ends in an error,** because a replay from another ledger proves nothing.
   `a_ledger_that_differs_in_the_replay_is_an_error` in [`repeatable.rs`](../crates/strayauth/tests/repeatable.rs)
5. **A smart wallet's approval is never assumed in silence.** You have to ask for it by name.
   `a_deployed_wallet_is_an_error_until_its_signature_is_assumed` in [`wallet.rs`](../crates/strayauth/tests/wallet.rs)

## Your own rules

6. **A rule that is wrong from the start is an error, not a finding.** The same goes for one that the ordinary call
   breaks. `an_invariant_that_is_false_from_the_start_is_an_error` and
   `an_invariant_that_the_call_itself_breaks_is_an_error` in [`invariants.rs`](../crates/strayauth/tests/invariants.rs)
7. **A rule whose code crashes after a replay is named, and that entry counts as not checked** (not released yet).
   `a_panic_after_a_replay_is_not_checked_and_has_a_name` in [`panics.rs`](../crates/strayauth/tests/panics.rs)

## The command line

8. **A server that fails is never a clean result.**
   `a_failing_server_is_never_a_clean_result` in [`replay.rs`](../crates/strayauth-cli/src/replay.rs)
9. **A result never mixes two states of the ledger** (not released yet). If an entry changed, the replay starts
   again, and gives up after three runs.
   `a_ledger_that_keeps_changing_is_an_error` in [`replay.rs`](../crates/strayauth-cli/src/replay.rs)
10. **The exit code separates "found something" from "could not check".** It is 1 for a finding and 2 for an error.
    `a_stray_entry_exits_with_one` and `bad_input_exits_with_two_and_explains_on_stderr` in
    [`cli.rs`](../crates/strayauth-cli/tests/cli.rs)

## Safety of the tool itself

11. **It cannot submit a transaction.** It calls three RPC methods, and all of them only read. The test server
    refuses any other method. `finds_the_stray_transfer_of_a_wasm_vault` in
    [`replay.rs`](../crates/strayauth-cli/src/replay.rs)
12. **Damaged input does not crash it.** `damaged_envelopes_never_panic` and `arbitrary_text_never_panics` in
    [`tx.rs`](../crates/strayauth-cli/src/tx.rs)
13. **The address of your RPC server, which may hold a key, is not in connection errors.**
    `connection_errors_do_not_leak_the_url` in [`rpc.rs`](../crates/strayauth-cli/src/rpc.rs)
14. **Names inside a transaction cannot add anything to a Markdown report.**
    `names_from_a_transaction_stay_in_their_cell` in [`markdown.rs`](../crates/strayauth-cli/src/markdown.rs)
15. **Names and errors cannot give GitHub a command through `--format github`** (not released yet).
    `a_line_break_in_a_name_or_an_error_does_not_begin_another_command` in
    [`github.rs`](../crates/strayauth-cli/src/github.rs)

CI runs these tests on Linux and Windows for every pull request.
