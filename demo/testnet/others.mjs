// Compares `strayauth replay` with Stellar testnet for contracts that other people wrote. Creates its
// own accounts, funds them with friendbot and forgets the keys. See docs/deployments/others.md.
//
// For every authorization entry of every call it asks strayauth for a verdict, and then tries on
// testnet what the verdict is about:
//   - a tied entry: the token transfer inside it, submitted alone, which should be refused;
//   - a stray entry: the call where the entry starts, submitted alone, first with that one entry and
//     then together with every other entry that starts at the same call.
// Only then is the call itself submitted, so the next call starts from a normal state.
//
// Usage: node others.mjs [DIR_WITH_WASM]   (default: ../../target/others)
// Needs scripts/build-others.sh and `cargo build -p strayauth-cli` to have run first.
import { join } from "node:path";
import {
  Address,
  Contract,
  Operation,
  authorizeEntry,
  nativeToScVal,
  rpc,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk";
import {
  NETWORK,
  address,
  attempt,
  build,
  create,
  fromRoot,
  fund,
  i128,
  predict,
  read,
  send,
  server,
  text,
  u32,
  u64,
  upload,
} from "./net.mjs";

const wasmDir = process.argv[2] ?? fromRoot("target/others");
const wasm = (name) => join(wasmDir, `${name}.wasm`);
const UNIT = 10_000_000n; // One whole token with 7 decimals.

const names = new Map(); // Address → the name used in the record.
const keys = new Map(); // Account address → its throwaway key.
const rows = [];

function named(value, name) {
  names.set(value, name);
  return value;
}
const nameOf = (value) => names.get(value) ?? `${value.slice(0, 8)}…`;
const scAddress = (sc) => Address.fromScAddress(sc).toString();

/** Who signs an entry. */
function authorizer(entry) {
  const credentials = entry.credentials;
  const found = credentials.address ?? credentials.addressV2 ?? credentials.addressWithDelegates?.addressCredentials;
  return scAddress(found.address);
}

/** A contract call in an entry's tree, or null for a contract creation. */
function callOf(invocation) {
  const fn = invocation.function;
  if (fn.type !== "sorobanAuthorizedFunctionTypeContractFn") return null;
  const parts = fn.contractFn ?? fn.value;
  return { contract: scAddress(parts.contractAddress), name: parts.functionName.toString(), args: parts.args };
}

/** The call where an entry starts. */
const rootCall = (entry) => callOf(entry.rootInvocation);

/** The first token transfer anywhere in an entry's tree. */
function firstTransfer(invocation) {
  const call = callOf(invocation);
  if (call?.name === "transfer") return call;
  for (const sub of invocation.subInvocations) {
    const found = firstTransfer(sub);
    if (found) return found;
  }
  return null;
}

const plain = (args) =>
  JSON.stringify(args.map((arg) => scValToNative(arg)), (_, v) => (typeof v === "bigint" ? v.toString() : v));
const sameCall = (a, b) => a.contract === b.contract && a.name === b.name && plain(a.args) === plain(b.args);
const calling = (contract, name, ...args) => ({ contract, name, args });
const invoke = (call, auth = []) =>
  Operation.invokeContractFunction({ contract: call.contract, function: call.name, args: call.args, auth });

async function balances(tokens, who) {
  return Promise.all(tokens.map((token) => read(stranger, token, "balance", address(who))));
}

function moved(tokens, before, after) {
  const parts = tokens
    .map((token, i) => [nameOf(token), after[i] - before[i]])
    .filter(([, change]) => change !== 0n)
    .map(([name, change]) => `${change > 0n ? "+" : ""}${change} ${name}`);
  return parts.length ? parts.join(", ") : "nothing";
}

/**
 * Asks strayauth about `operation`, tries each entry on testnet, then submits the call.
 * `tokens` are the balances that show what moved.
 */
async function examine(contract, call, tokens, inner = []) {
  const intended = await build(invoke(call), stranger);
  const findings = predict(intended.toXDR());
  const simulated = await server.simulateTransaction(intended, undefined, "record_allow_nonroot");
  if (rpc.Api.isSimulationError(simulated)) throw new Error(simulated.error);
  const { sequence } = await server.getLatestLedger();
  const signed = await Promise.all(
    simulated.result.auth.map((entry) => {
      return authorizeEntry(entry, keys.get(authorizer(entry)), sequence + 200, NETWORK);
    }),
  );
  const label = `${contract}.${call.name}`;
  console.log(`\n${label}`);
  console.log(`  call      ${intended.toXDR()}`);

  const spent = new Map(); // Entry → what used it up.
  for (const entry of signed) {
    const who = authorizer(entry);
    const root = rootCall(entry);
    const finding = findings.find(
      (f) => f.authorizer === who && f.root?.contract === root.contract && f.root?.function === root.name,
    );
    const predicted = finding ? finding.verdict : "missing";
    const row = { label, who: nameOf(who), root: `${nameOf(root.contract)}.${root.name}`, predicted };
    row.reason = finding?.reason ?? null;
    const tries = [];
    if (predicted === "tied") {
      const transfer = firstTransfer(entry.rootInvocation);
      if (transfer) tries.push([`the transfer alone`, invoke(transfer, [entry])]);
    } else {
      // The entry holds the arguments the contract authorized, which are not always the ones it
      // was called with (`require_auth_for_args`). Try both when they differ.
      const real = inner.find((c) => c.contract === root.contract && c.name === root.name) ?? root;
      if (!sameCall(real, root)) tries.push([`${row.root} with the arguments in the entry`, invoke(root, [entry])]);
      tries.push([`${row.root} with this entry only`, invoke(real, [entry])]);
      const together = signed.filter((other) => {
        const r = rootCall(other);
        return r.contract === root.contract && r.name === root.name;
      });
      if (together.length > 1) {
        tries.push([`${row.root} with all ${together.length} entries`, invoke(real, together), together]);
      }
    }
    row.tries = [];
    if (spent.has(entry)) {
      row.tries.push(spent.get(entry));
      tries.length = 0;
    }
    for (const [what, op, together = [entry]] of tries) {
      const before = await balances(tokens, who);
      const result = await attempt(op, stranger);
      const after = await balances(tokens, who);
      row.tries.push({ what, ...result, moved: moved(tokens, before, after) });
      if (result.accepted) {
        // These nonces are spent; nothing more can be tried with these entries.
        for (const other of together) spent.set(other, { what: `used up with ${row.who}'s entry`, ...result, moved: "see above" });
        break;
      }
    }
    console.log(`  ${row.who} signed ${row.root}: predicted ${predicted}${row.reason ? ` (${row.reason})` : ""}`);
    for (const t of row.tries) {
      const outcome = t.accepted ? `accepted, https://stellar.expert/explorer/testnet/tx/${t.hash}` : `refused: ${t.why}`;
      console.log(`    ${t.what}: ${outcome}; moved ${t.moved}`);
    }
    rows.push(row);
  }

  const users = [...new Set(signed.map(authorizer))];
  const before = await Promise.all(users.map((who) => balances(tokens, who)));
  const afterwards = await attempt(invoke(call, signed), stranger);
  const after = await Promise.all(users.map((who) => balances(tokens, who)));
  const changes = users.map((who, i) => `${nameOf(who)} ${moved(tokens, before[i], after[i])}`).join("; ");
  const outcome = afterwards.accepted ? `accepted (${afterwards.hash})` : `refused: ${afterwards.why}`;
  console.log(`  the call itself afterwards: ${outcome}; moved ${changes}`);
  for (const row of rows.filter((r) => r.label === label)) row.callAfterwards = afterwards.accepted;
}

// Accounts and tokens. The stranger deploys everything, is the admin of both test tokens, and
// submits every transaction. The users only ever sign authorization entries.
console.log("Funding three throwaway testnet accounts");
const [stranger, userA, userB] = await Promise.all([fund(), fund(), fund()]);
named(stranger.publicKey(), "stranger");
for (const [key, name] of [[userA, "user A"], [userB, "user B"]]) {
  keys.set(named(key.publicKey(), name), key);
}

const tokenHash = await upload(wasm("soroban_token_contract"), stranger);
const token = async (name, symbol) =>
  named(await create(tokenHash, stranger, [address(stranger), u32(7), text(name), text(symbol)]), symbol);
const tka = await token("Token A", "TKA");
const tkb = await token("Token B", "TKB");
for (const t of [tka, tkb]) {
  for (const user of [userA, userB]) await send(new Contract(t).call("mint", address(user), i128(10_000n * UNIT)), stranger);
}
console.log(`  TKA ${tka}\n  TKB ${tkb}`);

// 1. OpenZeppelin stellar-contracts, examples/fungible-vault. The user deposits their own TKA.
console.log("\nOpenZeppelin fungible-vault");
const vault = named(
  await create(await upload(wasm("fungible_vault_example"), stranger), stranger, [
    text("Vault share"),
    text("VSH"),
    address(tka),
    u32(0),
  ]),
  "vault",
);
console.log(`  vault ${vault}`);
await examine(
  "vault",
  calling(vault, "deposit", i128(100n * UNIT), address(userA), address(userA), address(userA)),
  [tka, vault],
);

// 2. Soroswap core: factory, pair and router. User A adds liquidity, then user B swaps.
console.log("\nSoroswap router, pair and factory");
const pairHash = await upload(wasm("soroswap_pair"), stranger);
const factory = named(await create(await upload(wasm("soroswap_factory"), stranger), stranger), "factory");
await send(new Contract(factory).call("initialize", address(stranger), nativeToScVal(pairHash)), stranger);
const router = named(await create(await upload(wasm("soroswap_router"), stranger), stranger), "router");
await send(new Contract(router).call("initialize", address(factory)), stranger);
await send(new Contract(factory).call("create_pair", address(tka), address(tkb)), stranger);
const pair = named(await read(stranger, factory, "get_pair", address(tka), address(tkb)), "pair");
console.log(`  factory ${factory}\n  router  ${router}\n  pair    ${pair}`);
const deadline = () => u64(BigInt(Math.floor(Date.now() / 1000)) + 3600n);
await examine(
  "router",
  calling(router, 
    "add_liquidity",
    address(tka),
    address(tkb),
    i128(1_000n * UNIT),
    i128(1_000n * UNIT),
    i128(0n),
    i128(0n),
    address(userA),
    deadline(),
  ),
  [tka, tkb, pair],
);
await examine(
  "router",
  calling(router, 
    "swap_exact_tokens_for_tokens",
    i128(10n * UNIT),
    i128(0n),
    xdr.ScVal.scvVec([address(tkb), address(tka)]),
    address(userB),
    deadline(),
  ),
  [tka, tkb],
);

// 3. soroban-examples atomic_swap and atomic_multiswap. User A offers TKA, user B offers TKB, and the
// multiswap pairs them. Each user authorizes `swap` with their own terms, not `multi_swap`.
console.log("\nsoroban-examples atomic_multiswap and atomic_swap");
const swap = named(await create(await upload(wasm("soroban_atomic_swap_contract"), stranger), stranger), "atomic_swap");
const multiswap = named(
  await create(await upload(wasm("soroban_atomic_multiswap_contract"), stranger), stranger),
  "atomic_multiswap",
);
console.log(`  atomic_swap      ${swap}\n  atomic_multiswap ${multiswap}`);
const offer = (user, amount, minimum) =>
  xdr.ScVal.scvVec([
    xdr.ScVal.scvMap([
      new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("address"), val: address(user) }),
      new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("amount"), val: i128(amount * UNIT) }),
      new xdr.ScMapEntry({ key: xdr.ScVal.scvSymbol("min_recv"), val: i128(minimum * UNIT) }),
    ]),
  ]);
await examine(
  "atomic_multiswap",
  calling(multiswap, "multi_swap", address(swap), address(tka), address(tkb), offer(userA, 100n, 90n), offer(userB, 95n, 90n)),
  [tka, tkb],
  // The call that multi_swap makes for this pair, with all of its arguments.
  [
    calling(
      swap,
      "swap",
      address(userA),
      address(userB),
      address(tka),
      address(tkb),
      i128(100n * UNIT),
      i128(90n * UNIT),
      i128(95n * UNIT),
      i128(90n * UNIT),
    ),
  ],
);

// What the record in docs/deployments/others.md says happened. A run that ends differently fails.
const EXPECTED = [
  ["vault.deposit", "user A", "tied", false],
  ["router.add_liquidity", "user A", "tied", false],
  ["router.swap_exact_tokens_for_tokens", "user B", "tied", false],
  ["atomic_multiswap.multi_swap", "user A", "refused", true],
  ["atomic_multiswap.multi_swap", "user B", "refused", true],
];

/** Whether testnet did what the verdict says: only `detached` and `broken` expect a transfer to pass. */
const agrees = (row) => row.tries.some((t) => t.accepted) === ["detached", "broken"].includes(row.predicted);

console.log("\nSummary");
let unexpected = 0;
for (const row of rows) {
  const accepted = row.tries.some((t) => t.accepted);
  const expected = EXPECTED.find(([label, who]) => label === row.label && who === row.who);
  const asRecorded = expected !== undefined && expected[2] === row.predicted && expected[3] === accepted;
  if (!asRecorded) unexpected += 1;
  console.log(
    `  ${row.label}, ${row.who}: predicted ${row.predicted}, testnet ${accepted ? "accepted" : "refused"}` +
      `, ${agrees(row) ? "agree" : "DISAGREE"}${asRecorded ? "" : ", NOT AS RECORDED"}`,
  );
}
if (rows.length !== EXPECTED.length) unexpected += 1;
console.log(`\n${rows.filter(agrees).length} of ${rows.length} entries: testnet did what strayauth predicted.`);
if (unexpected) {
  console.log(`${unexpected} result(s) differ from the record.`);
  process.exit(1);
}
console.log("Every result is as recorded.");
