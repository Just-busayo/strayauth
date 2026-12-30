// Shows stray authorizations being used on Stellar testnet, and the same attempts failing against
// the fixed contracts. Creates its own accounts, funds them with friendbot and forgets the keys.
// Before each attempt it asks `strayauth replay` for a prediction, and compares the two.
//
// Usage: node stray.mjs [DIR_WITH_WASM]   (default: ../../target/specimens)
// Needs scripts/build-wasm.sh and `cargo build -p strayauth-cli` to have run first. Set STRAYAUTH to
// use a program from somewhere else.
import { join } from "node:path";
import { Address, Asset, Contract, Operation, authorizeEntry, nativeToScVal, rpc } from "@stellar/stellar-sdk";
import { NETWORK, build, create, fromRoot, fund, predict, read as readAs, send, server, upload } from "./net.mjs";

const STROOPS = 10_000_000n; // 1 XLM
const wasmDir = process.argv[2] ?? fromRoot("target/specimens");

console.log("Funding three throwaway testnet accounts");
const [user, stranger, merchant] = await Promise.all([fund(), fund(), fund()]);
const xlm = Asset.native().contractId(NETWORK);
const userVal = new Address(user.publicKey()).toScVal();
const xlmVal = new Address(xlm).toScVal();
const amount = nativeToScVal(STROOPS, { type: "i128" });
const ORDER = nativeToScVal(1n, { type: "u64" });
const read = (contract, method, ...args) => readAs(stranger, contract, method, ...args);

// What the user signs for, where the money goes, and what they should have got for it.
const scenarios = {
  vault: {
    constructor: () => [xlmVal],
    prepare: async () => {},
    call: (id) => new Contract(id).call("deposit", userVal, amount),
    receiver: (id) => new Address(id).toScVal(),
    owed: async (id) => `${await read(id, "shares", userVal)} shares`,
  },
  checkout: {
    constructor: () => [xlmVal, new Address(merchant.publicKey()).toScVal()],
    prepare: (id) => send(new Contract(id).call("open", ORDER, amount), merchant),
    call: (id) => new Contract(id).call("pay", userVal, ORDER),
    receiver: () => new Address(merchant.publicKey()).toScVal(),
    owed: async (id) => `order paid: ${await read(id, "is_paid", ORDER)}`,
  },
};

async function deploy(name, constructorArgs) {
  const wasmHash = await upload(join(wasmDir, `${name}.wasm`), stranger);
  const id = await create(wasmHash, stranger, constructorArgs);
  console.log(`  contract  ${id}\n  wasm hash ${wasmHash.toString("hex")}`);
  return id;
}

/** Returns whether the network behaved as expected and as predicted. */
async function attempt(kind, variant) {
  const name = `${kind}_${variant}`;
  const scenario = scenarios[kind];
  console.log(`\n${name}`);
  const id = await deploy(name, scenario.constructor());
  await scenario.prepare(id);
  const receiver = scenario.receiver(id);

  // A relayer pays the fee, so the user signs an authorization entry and not the transaction.
  const intended = await build(scenario.call(id), stranger);
  console.log(`  call      ${intended.toXDR()}`);
  const predicted = predict(intended.toXDR())[0].verdict;
  console.log(`  predicted ${predicted}`);
  const simulated = await server.simulateTransaction(intended, undefined, "record_allow_nonroot");
  if (rpc.Api.isSimulationError(simulated)) throw new Error(simulated.error);
  const { sequence } = await server.getLatestLedger();
  const signed = await authorizeEntry(simulated.result.auth[0], user, sequence + 100, NETWORK);

  // The stranger ignores the contract and submits only the transfer, with the user's signed entry.
  const transfer = Operation.invokeContractFunction({
    contract: xlm,
    function: "transfer",
    args: [userVal, receiver, amount],
    auth: [signed],
  });
  const before = await read(xlm, "balance", receiver);
  let accepted = false;
  try {
    const { hash } = await send(transfer, stranger);
    accepted = true;
    console.log(`  transfer  accepted without the call`);
    console.log(`            https://stellar.expert/explorer/testnet/tx/${hash}`);
  } catch (error) {
    console.log(`  transfer  refused: ${String(error.message).split("\n")[0].slice(0, 120)}`);
  }
  const moved = (await read(xlm, "balance", receiver)) - before;
  console.log(`  moved     ${moved} stroops from the user`);
  console.log(`  user has  ${await scenario.owed(id)}`);
  const expected = variant === "loose";
  return accepted === expected && moved === (expected ? STROOPS : 0n) &&
    predicted === (expected ? "detached" : "tied");
}

const results = [];
for (const kind of Object.keys(scenarios)) {
  for (const variant of ["loose", "tied"]) results.push(await attempt(kind, variant));
}
const good = results.filter(Boolean).length;
console.log(`\n${good} of ${results.length} contracts behaved as expected and as strayauth predicted.`);
if (good !== results.length) process.exit(1);
