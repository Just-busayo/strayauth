# Checking a transaction

The `strayauth` program checks a transaction that somebody has built and nobody has signed yet. Use it
when you run a relayer, build a wallet, or want to look at a contract you did not write.

```sh
cargo install --git https://github.com/standing-order-labs/strayauth strayauth-cli
```

## Replay against a network

```sh
stellar contract invoke --network testnet --source alice --id CONTRACT_ID --build-only -- \
  deposit --from GABC... --amount 100 > tx.txt

strayauth replay --rpc-url https://soroban-testnet.stellar.org < tx.txt
```

On Windows, use `--tx-file tx.txt` instead of `< tx.txt`. It works in every shell. In Windows PowerShell
5.1, write the file with `| Out-File -Encoding utf8 tx.txt`, because `>` saves it as UTF-16 there.

The program reads the ledger entries the call needs, runs the call on your machine, and replays its
stray parts there. It does not ask for a key and it cannot submit anything. The transaction needs no
authorization entries and no signature, because the program records what would be needed.

The line under a stray entry gives the arguments of its call. For a transfer it names the amount and the
whole address of the recipient, shortened here to fit. Other values are cut after 24 characters.

Without invariants it can say `DETACHED` but never `BROKEN`. Read the lines that start with
`never written`. They name what the whole call stores and the detached part does not:

```text
call CB4I…JYMK.deposit
  DETACHED GDDL…7R6I signs CDLZ…CYSC.transfer; anyone holding it can submit it alone
             transfers 100 to CB4I…JYMK
             never written: CB4I…JYMK Shares(GDDL…7R6I)
               none before, 100 as intended, none after the replay
             the call the user signed for no longer works
```

The line below shows what the entry holds before the call, after the whole call and after the replay. It
appears when these values are whole numbers. `none` means that the entry does not exist at that moment.

## Replay from a file

A replay over RPC uses the ledger as it is now. To check the same state again later, or a ledger that the
servers no longer keep, save it with the Stellar CLI and replay from the file:

```sh
stellar snapshot create --network testnet --address CB4I...JYMK --out ledger.json
strayauth replay --ledger-file ledger.json --tx-file tx.txt
```

Name every contract the call touches with `--address`, and their code with `--wasm-hash` if needed: an
entry that is not in the file is missing for the replay. Nothing is read over the network, so the same file
and transaction always give the same report.

## Look at attached entries

```sh
strayauth entries < simulated-tx.txt
```

This works offline on a transaction that already carries entries. It says which of them start
somewhere other than the call. It cannot say whether the inner contract would accept them.

## In CI

The exit code is 0 when nothing was found, 1 when something was, and 2 when the check could not be
done. Accept a batch that is meant to come apart by naming the inner function:

```sh
strayauth replay --rpc-url "$STELLAR_RPC_URL" --allow claim --tx "$TX"
```

`--format json` prints [a stable format](../reference/json.md).

## If you find one in someone else's contract

Tell the owners in private first. A stray entry on a live contract can cost their users money, and a
public post tells everyone before it is repaired.
