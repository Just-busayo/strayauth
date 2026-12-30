# 12. Try every order of earlier entries, up to a limit

Status: accepted, 2026-12-30. Replaces [9](0009-retry-refused-entries-in-order.md).

## Context

Record 9 tries a refused entry once more after all the stray entries before it. A call that works only
after the first of them and not after the second is then reported as refused, which reads as safe.

## Decision

Try a refused entry after every combination of the stray entries before it, the shortest first, and each
combination in every order. Stop at the first that works, and report it in `after`. Stop as well after a
number of replays that the author sets with `max_orders`, 64 unless changed. An entry that reaches the limit
with orders left is skipped, because [not checked is not safe](0005-not-checked-is-not-safe.md).

## Consequences

- An entry that needs one earlier call and is blocked by another is found.
- `after` names the shortest combination, so it does not claim that an entry needs more than it does.
- Up to two earlier stray entries, every order fits in four replays. With many earlier entries the limit
  decides, and the report says so instead of calling the entry refused.

## Rejected

- **No limit.** Ten entries have almost ten million orders.
- **Stopping silently at the limit and saying refused.** That is the mistake this record removes.
