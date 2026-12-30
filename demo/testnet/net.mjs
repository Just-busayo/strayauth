// What the testnet scripts share: the network, throwaway accounts, deployments, and asking
// `strayauth replay` for a prediction. Nothing here can reach mainnet.
import { spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import {
  Address,
  Contract,
  Keypair,
  Networks,
  Operation,
  TransactionBuilder,
  nativeToScVal,
  rpc,
  scValToNative,
} from "@stellar/stellar-sdk";

export const RPC_URL = "https://soroban-testnet.stellar.org";
export const NETWORK = Networks.TESTNET; // Fixed on purpose. These scripts must never run on mainnet.
export const fromRoot = (path) => fileURLToPath(new URL(`../../${path}`, import.meta.url));
export const strayauth = process.env.STRAYAUTH ?? fromRoot("target/debug/strayauth");
export const server = new rpc.Server(RPC_URL);

export const address = (who) => new Address(typeof who === "string" ? who : who.publicKey()).toScVal();
export const i128 = (value) => nativeToScVal(BigInt(value), { type: "i128" });
export const u32 = (value) => nativeToScVal(value, { type: "u32" });
export const u64 = (value) => nativeToScVal(BigInt(value), { type: "u64" });
export const text = (value) => nativeToScVal(value, { type: "string" });

/** A new account with test XLM from friendbot. Its key is never written down. */
export async function fund() {
  const key = Keypair.random();
  const response = await fetch(`https://friendbot.stellar.org/?addr=${key.publicKey()}`);
  if (!response.ok) throw new Error(`friendbot answered ${response.status}; try again later`);
  return key;
}

export async function build(operation, key) {
  const account = await server.getAccount(key.publicKey());
  return new TransactionBuilder(account, { fee: "2000000", networkPassphrase: NETWORK })
    .addOperation(operation)
    .setTimeout(60)
    .build();
}

export async function send(operation, key) {
  const tx = await server.prepareTransaction(await build(operation, key));
  tx.sign(key);
  const sent = await server.sendTransaction(tx);
  if (sent.status === "ERROR") throw new Error("the network rejected the transaction");
  const done = await server.pollTransaction(sent.hash, { attempts: 30 });
  if (done.status !== "SUCCESS") throw new Error(`transaction ${sent.hash} ended as ${done.status}`);
  return { hash: sent.hash, value: done.returnValue };
}

/** Calls a function without submitting anything, as `reader`. */
export async function read(reader, contract, method, ...args) {
  const tx = await build(new Contract(contract).call(method, ...args), reader);
  const result = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(result)) throw new Error(result.error);
  return scValToNative(result.result.retval);
}

/** Uploads a WASM file once and returns its hash. */
export async function upload(path, key) {
  const wasm = readFileSync(path);
  const hash = createHash("sha256").update(wasm).digest();
  await send(Operation.uploadContractWasm({ wasm }), key);
  return hash;
}

/** Creates a contract from an uploaded hash and returns its address. */
export async function create(wasmHash, key, constructorArgs = []) {
  const created = await send(
    Operation.createCustomContract({
      address: new Address(key.publicKey()),
      wasmHash,
      salt: randomBytes(32),
      constructorArgs,
    }),
    key,
  );
  return scValToNative(created.value);
}

/** What `strayauth replay` says about a transaction that nobody has signed: one finding per entry. */
export function predict(xdr) {
  const args = ["replay", "--format", "json", "--rpc-url", RPC_URL];
  const run = spawnSync(strayauth, args, { input: xdr, encoding: "utf8" });
  if (run.error) throw new Error(`cannot run ${strayauth}: build it with cargo build -p strayauth-cli`);
  if (run.status > 1 || run.status === null) throw new Error(`strayauth: ${run.stderr}`);
  return JSON.parse(run.stdout).findings;
}

/** Submits `operation` and says whether the network took it, without throwing. */
export async function attempt(operation, key) {
  try {
    const { hash } = await send(operation, key);
    return { accepted: true, hash, why: null };
  } catch (error) {
    return { accepted: false, hash: null, why: String(error.message).split("\n")[0].slice(0, 120) };
  }
}
