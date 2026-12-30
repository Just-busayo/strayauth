# 12. Ask for the obvious entries together

Status: accepted, 2026-12-30

## Context

[Decision 7](0007-read-the-ledger-on-demand.md) fetches each entry when the host asks for it, so each one costs a
request. Public servers limit requests, and a call through several contracts can reach that limit.

## Decision

Decision 7 stays, with this addition. Before the call runs, send two requests:

- one for the called contract, and for the contracts and accounts that the transaction names in its arguments and in
  the attached entries;
- one for the code of these contracts, which only the first answer reveals.

Everything else is still fetched on demand. Entries that came early and were never used are left out of the second
look from [decision 11](0011-check-for-changes-after-a-replay.md).

## Consequences

- A replay needs fewer requests. A test counts them.
- An address in the transaction may turn out not to be needed. That costs one more key in a request, and never a new
  run.
- If one of the two requests fails, there is no result, as for every other lookup.

## Rejected

- **Only what is certain.** Before the call runs, that is one contract and then its code: two requests, as before.
- **Balances and storage of the named contracts.** Which keys a contract reads is known only once it runs.
