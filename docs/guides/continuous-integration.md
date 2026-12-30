# Continuous integration

## Your contract's tests

A probe is an ordinary test. If your CI runs `cargo test`, nothing else is needed.

To see that the check works, take the `require_auth` out of the outer function once and watch the test
fail. If it still passes, the probe does not make the call you think it does.

## A deployed contract

Check the transactions your app builds, on a schedule or before a release. Build each one without
signing it, and give it to the Action in this repository. It downloads a release for Linux or Windows, checks its
checksum, runs `strayauth replay` and writes the result to the job summary:

```yaml
name: Stray authorizations
on:
  schedule:
    - cron: "0 5 * * 1"
permissions:
  contents: read
jobs:
  replay:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: ./build-deposit-transaction.sh > tx.txt
      # Replace COMMIT with the full hash of a commit of strayauth that you have looked at.
      - uses: standing-order-labs/strayauth@COMMIT
        with:
          version: 0.1.1
          transaction: tx.txt
          rpc-url: ${{ secrets.RPC_URL }}
```

`build-deposit-transaction.sh` stands for whatever your app uses to build one. It must not sign.

| Input | Meaning |
| --- | --- |
| `version` | The release to use. Required, and without a default, so that a new one cannot change your results unnoticed. |
| `transaction` | The path of a UTF-8 file that holds the transaction. Required. |
| `command` | `replay`, the default, or `entries`, which works offline. |
| `rpc-url` | A Stellar RPC server. `replay` needs it. |
| `options` | More [options](../reference/cli.md) of the command, one argument per line. They never go through a shell. |

The step fails exactly when the program does: with exit code 1 on a finding, and with 2 when the check could not be
done. Treat both as a failure. When a server is unreliable, repeat the step instead of ignoring code 2.
[`try-the-action.yml`](../../.github/workflows/try-the-action.yml) runs it in this repository. There are releases for
Linux and Windows; on macOS, install from source as below.

### From source

```yaml
name: Stray authorizations
on:
  schedule:
    - cron: "0 5 * * 1"
permissions:
  contents: read
jobs:
  replay:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: cargo install --locked --git https://github.com/standing-order-labs/strayauth strayauth-cli
      - run: ./build-deposit-transaction.sh > tx.txt
      - run: strayauth replay --rpc-url "$RPC_URL" < tx.txt
        env:
          RPC_URL: ${{ secrets.RPC_URL }}
```

To see the result on the job's page, add `--format markdown` and append the output to
`$GITHUB_STEP_SUMMARY`. The exit code stays the same.

## Annotations on a pull request

With `--format github`, each finding becomes an annotation, and GitHub shows it on the pull request itself:

```yaml
      - run: strayauth --format github replay --rpc-url "$RPC_URL" --allow claim < tx.txt
        env:
          RPC_URL: ${{ secrets.RPC_URL }}
```

There is one for each finding that affects the exit code: a part that can be submitted alone, and an entry that
could not be checked. What `--allow` accepts gets none, and neither does an entry in order. If there is nothing to
report, the output is empty. An error that ends the check, such as network trouble, is in the log as before.

The annotations belong to the job and not to a line of code. A pull request from a fork gets no secrets, so use an
address without a key there.

## Accepting a finding

When a function is meant to come apart, name it. Then the job still fails on anything new:

- in a test, `assert_no_stray_auth_except(&["claim"])`;
- on the command line, `--allow claim`;
- in the Action, `--allow` and `claim` on two lines of `options`.

Write the reason next to it.
