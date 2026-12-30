# Testnet record: contracts by other people

What was deployed, and what happened, on 2026-12-30, with strayauth at commit `482abc8`. The
[first record](testnet.md) used four contracts written for this repository. These were written by
other people, who did not have this tool in mind. Testnet is reset from time to time, and these
contracts then disappear.

## What was tried

Three throwaway accounts were created and funded through friendbot: a stranger, user A and user B.
The stranger deployed everything and submitted every transaction. The users only signed
authorization entries, as they would for a relayer.

For each call, `strayauth replay` was given the unsigned transaction and gave a verdict for every
entry. Then, on testnet:

- for a **tied** entry, the token transfer inside it was submitted alone, with the signed entry;
- for a **stray** entry, the call where the entry starts was submitted alone: first with only that
  entry, then together with every other entry that starts at the same call.

After that the call itself was submitted with the same entries.

## What happened

| Contract | Call | Entry | Predicted | Testnet | Agree |
| --- | --- | --- | --- | --- | --- |
| OpenZeppelin `fungible-vault` | `deposit` | user A, starts at `deposit` | `tied` | the transfer alone refused in simulation, `Error(Auth, InvalidAction)` | yes |
| Soroswap router | `add_liquidity` | user A, starts at `add_liquidity` | `tied` | the transfer alone refused in simulation, `Error(Auth, InvalidAction)` | yes |
| Soroswap router | `swap_exact_tokens_for_tokens` | user B, starts at `swap_exact_tokens_for_tokens` | `tied` | the transfer alone refused in simulation, `Error(Auth, InvalidAction)` | yes |
| soroban-examples `atomic_multiswap` | `multi_swap` | user A, starts at `atomic_swap.swap` | `refused` | `swap` with A's entry only: refused. With A's and B's entries: [accepted](https://stellar.expert/explorer/testnet/tx/254c0f9678fd87717c4f9416985bf89d53d16cedf44907f68747d8903311fd53) | **no** |
| soroban-examples `atomic_multiswap` | `multi_swap` | user B, starts at `atomic_swap.swap` | `refused` | used up by the same [transaction](https://stellar.expert/explorer/testnet/tx/254c0f9678fd87717c4f9416985bf89d53d16cedf44907f68747d8903311fd53) | **no** |

Each call itself went through afterwards:

| Call | Transaction | What moved |
| --- | --- | --- |
| `vault.deposit` | [`03294f3b…`](https://stellar.expert/explorer/testnet/tx/03294f3b7cdcba6de8e91154de7a48599b43bfb4e2aaedaba42971caa1dd63b3) | user A: −100 TKA, +100 vault shares |
| `router.add_liquidity` | [`5f2af8dc…`](https://stellar.expert/explorer/testnet/tx/5f2af8dc433a161c6e28c3946756180b58d5569052367b59fad7b85c85123b57) | user A: −1,000 TKA, −1,000 TKB, +999.9999 pair shares |
| `router.swap_exact_tokens_for_tokens` | [`869b8913…`](https://stellar.expert/explorer/testnet/tx/869b891348a0183207876a7c90102a4de730a0c9cd3f93ee1986aa008fbbf179) | user B: −10 TKB, +9.8715803 TKA |
| `atomic_multiswap.multi_swap` | [`07080e29…`](https://stellar.expert/explorer/testnet/tx/07080e29678c87e62bb31a54decbf6ef23b6419b7f465b4bc655caee12eec708) | nothing: both entries were already used, `try_swap` failed, and `multi_swap` does not fail when a swap does |

Two earlier runs on the same day, with other copies, gave the same verdicts and the same outcomes.

### Why the multiswap disagrees

`atomic_swap.swap` checks each user with `require_auth_for_args`, over the user's own terms only:

```rust
a.require_auth_for_args((token_a.clone(), token_b.clone(), amount_a, min_b_for_a).into_val(&env));
```

So the entry holds those four values, and not the eight arguments that `swap` is called with. strayauth
replays the call where a stray entry starts with the arguments in the entry. That call cannot even
start: on testnet it fails with `Error(WasmVm, UnexpectedSize)`, and in the replay with
`Error(Context, InvalidAction)`. The verdict `refused` comes from that, and not from the contract
refusing the entry.

Called with its real arguments, `swap` needs both users' entries. One entry alone is refused, as
predicted. With both entries the swap went through without `multi_swap`. The replay of user B's entry
would have found this: it submits user A's call first, holding both entries. But it also uses the
arguments in the entry, and fails the same way.

This is not a fault in either contract. Each user signed their own terms, and the swap paid each of
them exactly what `multi_swap` would have: user A gave 90 TKA and got 90 TKB, and user B the other way
round. What the stranger can do is choose the pairs that `multi_swap` would have chosen, which is what
[Concepts](../concepts.md#harmless-stray-entries) calls a harmless stray entry. The difference is in
the verdict, and is described in [Limitations](../limitations.md).

## Contracts

| Project | License | Commit | Contracts |
| --- | --- | --- | --- |
| [OpenZeppelin stellar-contracts](https://github.com/OpenZeppelin/stellar-contracts) | MIT | `e330dec8ca6091cb837e7ce86ac49cf4e006f4b7` | `examples/fungible-vault` |
| [Soroswap core](https://github.com/soroswap/core) | Apache-2.0 | `6438eb78a5470a82bb857ab029fa5da58135b6dd` | router, pair and factory, under `contracts` there |
| [soroban-examples](https://github.com/stellar/soroban-examples) | Apache-2.0 | `2c482d3eafba836731fcde04569bf07aeac0aeaa` | `atomic_multiswap`, `atomic_swap`, and `token` for TKA and TKB |

Built from source with `scripts/build-others.sh`, on macOS on arm64:

| WASM | SHA-256 | Deployed at |
| --- | --- | --- |
| `fungible_vault_example` | `0092e63659fc62718d388352e42f8226ea1163d5f4620dc043828bb1642c72cc` | `CDMJ337R62TDESAVVACFT5XKSYD5FOYTKO2SQQA25EMPR4B67SQCZLJR` |
| `soroswap_router` | `d4a26f9bcb44a480bc9663be16fbc0ccfb56c112ca57a3c0d4cad5953e72de2b` | `CAVSXWQOVU2RZUPWIZJLFHEBOIS6FHPNX5FESQVELXCIJW7DX6JLEIYQ` |
| `soroswap_factory` | `f794451921fe29df64fc17db1bc339241847e72289c0041dfef4b1426ce5c2d9` | `CCLS7KPU5ZZKYGPLPH5SLBWFPX3HTGCYJW72PHMN6JZL7KNPAR2XF4GT` |
| `soroswap_pair` | `08ee281d5ab674539eb31831ab7d5a75f1b0be7cc71357c8e4a9904d61674e05` | `CDQ3OAOLEPV3XNN5KFS26C6EARBNEF5CP5UF3NVXISYEKN65ZE35P7U3`, made by the factory |
| `soroban_atomic_multiswap_contract` | `2d6758aeca77c31f7a7c76b0b5979a183c84b16de4a7f0485a1e1bbc00a51b31` | `CALMWFIKWXOSDEHHF2OJMJCE7JKJH4ZYZJ2DDAI67ADSIFE74BHCSIRH` |
| `soroban_atomic_swap_contract` | `c9564f0546c3671359cabc45c5546cb3994426426c0d79e63a405cb9e76541de` | `CD7DSQT2L27CGE5YARI7EF4YLP2RGIGD7SDR7KNVGXEA7DMQWCA5XIVS` |
| `soroban_token_contract` | `6f390f114bc68dfb79601a3d93019fec242730f69c842fcea4c40fec8f148e96` | TKA `CAAL65GLWKIYLFV7QTNM2LJATSSSDDMV47OVGC42GJ22GXZMNUYWNIFB`, TKB `CDBIUINJMWYCMZI4D4EKSCJJU7J62IKREEU6LANIJ6HFEZCIH25J4JYE` |

Nothing was changed in any of them. Soroswap is on soroban-sdk 20.2, and two things were needed to
build it with a current compiler: lints are capped at warnings, because its dependencies deny warnings
about cfg names that newer compilers report, and it is built with this repository's Rust 1.95.0,
because its `ethnum` does not compile on the newest. Neither changes its code.

## Versions

| | |
| --- | --- |
| Network | testnet, protocol 30 |
| strayauth | `482abc8` |
| stellar-cli | 30.0.1 |
| Rust | 1.101.0 for OpenZeppelin and soroban-examples, as their toolchain files say; 1.95.0 for Soroswap |
| @stellar/stellar-sdk | 17.5.0 |
| Node.js | 26.4.0 |

## Do it again

You need stellar-cli 30 and Node.js 22 or later. The script creates and funds its own accounts and
never writes a key to disk. It deploys new copies, so the addresses will differ, and so can the WASM
hashes on another system.

```sh
scripts/build-others.sh
cargo build -p strayauth-cli
cd demo/testnet
npm ci
npm run others
```

It prints every verdict and every attempt, and ends with an error if any result differs from this
record.
