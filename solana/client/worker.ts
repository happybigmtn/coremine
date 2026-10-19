// The Solana mining worker: one command, one config file, one JSON status document.
// Before anything is signed it runs a mandatory preflight (local inputs, genesis,
// deployment admission, signer possession, fee cap and balance against budget),
// then mines one epoch from a cold state root to collection and rent cleanup.
import { parseArgs } from "node:util";
import { access, constants, lstat, mkdir, readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  address,
  appendTransactionMessageInstructions,
  compileTransaction,
  createKeyPairSignerFromBytes,
  createSolanaRpc,
  createTransactionMessage,
  getBase64Decoder,
  setTransactionMessageFeePayer,
  setTransactionMessageLifetimeUsingBlockhash,
  type Address,
  type KeyPairSigner,
  type TransactionMessageBytesBase64,
} from "@solana/kit";
import { getSetComputeUnitLimitInstruction, getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import {
  admitNativeDeploymentV1,
  copyNativeDeploymentAdmissionV1,
  openNativeMiningV1,
  type NativeDeploymentAdmissionV1,
} from "./native-client.js";
import type { NativeRpc } from "./transactions.js";

const U64_MAX = (1n << 64n) - 1n;
/** Transactions of one measured direct epoch journey: start, seed, commitment,
 * 96 proof-phase submissions (begin, 5 uploads, 89 verifier steps, admission),
 * collection and one atomic rent cleanup. Each is capped by the per-transaction fee cap. */
export const EPOCH_TRANSACTIONS = 101n;
/** The largest compute budget one transaction may request. */
const MAXIMUM_COMPUTE_UNITS = 1_400_000;
/** Consecutive failed steps before the worker stops with `mining_failed`. */
const RETRIES = 10;

export interface NativeWorkerStatusV1 {
  version: 1;
  family: "solana";
  status: "refused" | "failed" | "collected" | "expired";
  reason?: string;
  detail?: string;
  [field: string]: unknown;
}
export interface NativeWorkerCommandResultV1 { exitCode: 0 | 1 | 2; output: NativeWorkerStatusV1 }

interface NativeWorkerConfigV1 {
  rpcUrls: readonly [string, string];
  keypairPath: string;
  currency: Address;
  recipient: Address;
  deploymentManifest: string;
  budget: { maximumFeeLamports: bigint; maximumRentLamports: bigint; reserveLamports: bigint;
    maximumPriorityMicroLamports: bigint };
  minerExecutable: string;
  stateRoot: string;
  pollIntervalMs: number;
}

/** A refusal before any transaction is signed: `reason` is a stable code. */
class Refused extends Error {
  constructor(readonly reason: string, readonly detail: string, readonly fields: Record<string, unknown> = {}) {
    super(detail);
  }
}

function parseWorkerArguments(argv: ReadonlyArray<string>): { action: "start"; config: string } {
  let parsed;
  try {
    parsed = parseArgs({ args: Array.from(argv), options: { config: { type: "string" } },
      strict: true, allowPositionals: true, tokens: true });
  } catch { throw new Refused("invalid_arguments", "usage: worker.ts start --config <file>"); }
  const flags = parsed.tokens.filter((token) => token.kind === "option");
  if (parsed.positionals.length !== 1 || parsed.positionals[0] !== "start" || flags.length !== 1
    || typeof parsed.values.config !== "string" || parsed.tokens.some((token) => token.kind === "option-terminator"))
    throw new Refused("invalid_arguments", "usage: worker.ts start --config <file>");
  return { action: "start", config: parsed.values.config };
}

const CONFIG_FIELDS = ["version", "rpcUrls", "keypairPath", "currency", "recipient", "deploymentManifest",
  "budget", "minerExecutable", "stateRoot"];
const BUDGET_FIELDS = ["maximumFeeLamports", "maximumRentLamports", "reserveLamports", "maximumPriorityMicroLamports"];

async function loadConfig(path: string): Promise<NativeWorkerConfigV1> {
  const invalid = (detail: string) => new Refused("invalid_config", detail);
  let value: unknown;
  try { value = JSON.parse(await readFile(path, "utf8")); }
  catch { throw invalid("the config file is missing or is not JSON"); }
  const record = (item: unknown, required: ReadonlyArray<string>, optional: ReadonlyArray<string> = []) => {
    if (typeof item !== "object" || item === null || Array.isArray(item)) throw invalid("expected a JSON object");
    const keys = Object.keys(item);
    for (const key of keys) if (!required.includes(key) && !optional.includes(key)) throw invalid(`unsupported field ${key}`);
    for (const key of required) if (!keys.includes(key)) throw invalid(`missing field ${key}`);
    return item as Record<string, unknown>;
  };
  const config = record(value, CONFIG_FIELDS, ["pollIntervalMs"]);
  if (config.version !== 1) throw invalid("version must be 1");
  const text = (field: string) => {
    const item = config[field];
    if (typeof item !== "string" || item.length === 0) throw invalid(`${field} must be a nonempty string`);
    return item;
  };
  const addressField = (field: string) => {
    try { return address(text(field)); } catch (thrown) {
      if (thrown instanceof Refused) throw thrown;
      throw invalid(`${field} must be a Solana address`);
    }
  };
  const decimal = (item: unknown, field: string, max = U64_MAX) => {
    if (typeof item !== "string" || !/^(0|[1-9][0-9]*)$/.test(item) || BigInt(item) > max)
      throw invalid(`${field} must be a canonical unsigned decimal string`);
    return BigInt(item);
  };
  const urls = config.rpcUrls;
  if (!Array.isArray(urls) || urls.length !== 2 || urls.some((url) => typeof url !== "string") || urls[0] === urls[1])
    throw invalid("rpcUrls must be two distinct URLs");
  for (const url of urls as Array<string>) {
    let parsed: URL;
    try { parsed = new URL(url); } catch { throw invalid("rpcUrls must be URLs"); }
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") throw invalid("rpcUrls must be http or https");
  }
  const budget = record(config.budget, BUDGET_FIELDS);
  const parsedBudget = {
    maximumFeeLamports: decimal(budget.maximumFeeLamports, "budget.maximumFeeLamports"),
    maximumRentLamports: decimal(budget.maximumRentLamports, "budget.maximumRentLamports"),
    reserveLamports: decimal(budget.reserveLamports, "budget.reserveLamports"),
    maximumPriorityMicroLamports: decimal(budget.maximumPriorityMicroLamports, "budget.maximumPriorityMicroLamports"),
  };
  if (parsedBudget.maximumFeeLamports === 0n) throw invalid("budget.maximumFeeLamports must be positive");
  const base = dirname(resolve(path));
  const local = (field: string) => resolve(base, text(field));
  const poll = config.pollIntervalMs === undefined ? 2000n
    : decimal(config.pollIntervalMs, "pollIntervalMs", 3_600_000n);
  return {
    rpcUrls: [urls[0] as string, urls[1] as string], keypairPath: local("keypairPath"),
    currency: addressField("currency"), recipient: addressField("recipient"),
    deploymentManifest: local("deploymentManifest"), budget: parsedBudget,
    minerExecutable: local("minerExecutable"), stateRoot: local("stateRoot"), pollIntervalMs: Number(poll),
  };
}

const privateToUser = (stat: Awaited<ReturnType<typeof lstat>>) =>
  stat.uid === process.getuid?.() && (Number(stat.mode) & 0o077) === 0;

/** Reads a Solana CLI keypair file (64-byte JSON array) only when it is private to this user. */
async function loadSigner(path: string): Promise<KeyPairSigner> {
  let stat;
  try { stat = await lstat(path); } catch { throw new Refused("invalid_keypair", "the keypair file is missing"); }
  if (stat.isSymbolicLink() || !stat.isFile() || !privateToUser(stat))
    throw new Refused("keypair_permissions", "the keypair file must be a regular file owned by this user with mode 0600 or stricter");
  let bytes: unknown;
  try { bytes = JSON.parse(await readFile(path, "utf8")); } catch { bytes = undefined; }
  if (!Array.isArray(bytes) || bytes.length !== 64
    || bytes.some((item) => typeof item !== "number" || !Number.isInteger(item) || item < 0 || item > 255))
    throw new Refused("invalid_keypair", "the keypair file must hold a JSON array of 64 bytes");
  try { return await createKeyPairSignerFromBytes(Uint8Array.from(bytes as Array<number>)); }
  catch { throw new Refused("signer_not_possessed", "the keypair's private key does not produce its public key"); }
}

async function checkMiner(path: string) {
  try {
    const stat = await lstat(resolve(path));
    if (!stat.isFile()) throw new Error("not a file");
    await access(path, constants.X_OK);
  } catch { throw new Refused("miner_unavailable", "the miner binary is missing or not executable"); }
}

/** An existing state root must be a private directory; a missing one is created after preflight. */
async function checkStateRoot(path: string) {
  let stat;
  try { stat = await lstat(path); } catch (thrown) {
    if (thrown instanceof Error && "code" in thrown && thrown.code === "ENOENT") {
      const parent = await lstat(dirname(path)).catch(() => undefined);
      if (!parent?.isDirectory()) throw new Refused("state_root_unsafe", "the state root's parent directory is missing");
      return;
    }
    throw new Refused("state_root_unsafe", "the state root cannot be inspected");
  }
  if (stat.isSymbolicLink() || !stat.isDirectory() || !privateToUser(stat))
    throw new Refused("state_root_unsafe", "the state root must be a directory owned by this user with mode 0700 or stricter");
}

async function loadManifest(path: string, currency: Address): Promise<NativeDeploymentAdmissionV1> {
  let manifest: NativeDeploymentAdmissionV1;
  try { manifest = copyNativeDeploymentAdmissionV1(JSON.parse(await readFile(path, "utf8")) as NativeDeploymentAdmissionV1); }
  catch { throw new Refused("invalid_deployment_manifest", "the deployment manifest is missing or not a version 1 admission manifest"); }
  if (manifest.currency !== currency)
    throw new Refused("invalid_deployment_manifest", "the deployment manifest pins another currency");
  return manifest;
}

const message = (thrown: unknown) => (thrown instanceof Error ? thrown.message : String(thrown)).slice(0, 300);

interface Preflight {
  rpc: NativeRpc;
  boundaryRpcs: readonly [{ identity: string; rpc: NativeRpc }, { identity: string; rpc: NativeRpc }];
  genesis: string;
  report: Record<string, string>;
}

async function chainPreflight(config: NativeWorkerConfigV1, signer: KeyPairSigner,
  manifest: NativeDeploymentAdmissionV1): Promise<Preflight> {
  const rpcs = config.rpcUrls.map((url) => createSolanaRpc(url));
  const [rpc, other] = [rpcs[0]!, rpcs[1]!];
  let genesis: Array<string>;
  try { genesis = await Promise.all(rpcs.map((item) => item.getGenesisHash().send())); }
  catch { throw new Refused("rpc_unavailable", "an RPC endpoint did not answer getGenesisHash"); }
  if (genesis[0] !== genesis[1]) throw new Refused("rpc_genesis_disagrees", "the two RPC endpoints serve different chains");
  if (genesis[0] !== manifest.genesis)
    throw new Refused("genesis_mismatch", "the RPC chain is not the deployment manifest's chain",
      { rpcGenesis: genesis[0], manifestGenesis: manifest.genesis });
  const boundaryRpcs = [{ identity: config.rpcUrls[0], rpc }, { identity: config.rpcUrls[1], rpc: other }] as const;
  let admitted: bigint;
  try {
    admitted = (await admitNativeDeploymentV1({ rpc, boundaryRpcs, currency: config.currency,
      deploymentAdmission: manifest })).minimumContextSlot;
  } catch (thrown) { throw new Refused("deployment_not_admitted", message(thrown)); }
  // The fee of a one-signer transaction at the full compute limit and the priority cap
  // bounds every worker transaction; it must fit the per-transaction fee cap.
  let fee: bigint | null;
  try {
    const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
    const compiled = compileTransaction(appendTransactionMessageInstructions([
      getSetComputeUnitLimitInstruction({ units: MAXIMUM_COMPUTE_UNITS }),
      getSetComputeUnitPriceInstruction({ microLamports: config.budget.maximumPriorityMicroLamports }),
    ], setTransactionMessageLifetimeUsingBlockhash(lifetime,
      setTransactionMessageFeePayer(signer.address, createTransactionMessage({ version: 0 })))));
    fee = (await rpc.getFeeForMessage(getBase64Decoder().decode(compiled.messageBytes) as TransactionMessageBytesBase64,
      { commitment: "finalized" }).send()).value;
  } catch { throw new Refused("rpc_unavailable", "the RPC endpoint did not quote a transaction fee"); }
  if (fee === null) throw new Refused("rpc_unavailable", "the RPC endpoint did not quote a transaction fee");
  if (fee > config.budget.maximumFeeLamports)
    throw new Refused("fee_cap_exceeded", "a transaction at the priority cap costs more than the per-transaction fee cap",
      { feeLamports: fee.toString(), maximumFeeLamports: config.budget.maximumFeeLamports.toString() });
  let balance: bigint;
  try { balance = (await rpc.getBalance(signer.address, { commitment: "finalized" }).send()).value; }
  catch { throw new Refused("rpc_unavailable", "the RPC endpoint did not report the payer balance"); }
  const required = EPOCH_TRANSACTIONS * config.budget.maximumFeeLamports + config.budget.maximumRentLamports
    + config.budget.reserveLamports;
  if (balance < required)
    throw new Refused("insufficient_funds", "the payer cannot cover one epoch's fees at the fee cap, the rent cap and the reserve",
      { payer: signer.address, balanceLamports: balance.toString(), requiredLamports: required.toString() });
  return { rpc, boundaryRpcs, genesis: genesis[0]!, report: { genesis: genesis[0]!, admittedSlot: admitted.toString(),
    feeLamports: fee.toString(), balanceLamports: balance.toString(), requiredLamports: required.toString() } };
}

const WAITING = new Set(["pending", "waiting-start", "waiting-starting-block", "waiting-starting-hash",
  "waiting-boundary", "waiting-finality"]);
/** Per-transaction states; progress reports the others once each. */
const QUIET = new Set(["pending", "submitted"]);
const sleep = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));
async function start(configPath: string): Promise<NativeWorkerCommandResultV1> {
  const config = await loadConfig(configPath);
  const signer = await loadSigner(config.keypairPath);
  await checkMiner(config.minerExecutable);
  await checkStateRoot(config.stateRoot);
  const manifest = await loadManifest(config.deploymentManifest, config.currency);
  const preflight = await chainPreflight(config, signer, manifest);
  const identity = { currency: config.currency, recipient: config.recipient, payer: signer.address,
    stateRoot: config.stateRoot, preflight: preflight.report };
  try {
    await mkdir(config.stateRoot, { mode: 0o700 }).catch((thrown: unknown) => {
      if (!(thrown instanceof Error && "code" in thrown && thrown.code === "EEXIST")) throw thrown;
    });
    const options = { rpc: preflight.rpc, boundaryRpcs: preflight.boundaryRpcs, signer, currency: config.currency,
      recipient: config.recipient, directory: join(config.stateRoot, "journeys", "0001"),
      expectedGenesis: preflight.genesis, minerExecutable: config.minerExecutable,
      maximumPriorityMicroLamports: config.budget.maximumPriorityMicroLamports,
      miningBudget: { maximumFeeLamports: config.budget.maximumFeeLamports,
        maximumRentLamports: config.budget.maximumRentLamports, reserveLamports: config.budget.reserveLamports },
      deploymentAdmission: manifest, recoverRent: true, cleanupMode: "atomic-direct-v1" as const };
    let previous = "", failures = 0;
    const report = (observed: Record<string, string>) => {
      const line = JSON.stringify(observed);
      if (line !== previous && !QUIET.has(observed.state ?? "")) process.stderr.write(`${JSON.stringify({ progress: observed })}\n`);
      previous = line;
    };
    // Every step rereads chain state and its journal, so a transient observation
    // (a slot moving between two providers' reads, a lagging endpoint) is retried.
    // A retained failure repeats on every attempt and ends the run.
    const attempt = async <T>(step: () => Promise<T>): Promise<T | undefined> => {
      try {
        const value = await step();
        failures = 0;
        return value;
      } catch (thrown) {
        if (++failures >= RETRIES) throw thrown;
        process.stderr.write(`${JSON.stringify({ retry: { attempt: failures, detail: message(thrown) } })}\n`);
        await sleep(config.pollIntervalMs);
        return undefined;
      }
    };
    let selected: Extract<Awaited<ReturnType<typeof openNativeMiningV1>>, { phase: "mining" }> | undefined;
    while (!selected) {
      const step = await attempt(() => openNativeMiningV1(options));
      if (!step) continue;
      if (step.phase === "mining") { selected = step; break; }
      report({ phase: "bootstrap", state: step.bootstrap.state,
        ...(step.bootstrap.epochNumber ? { epochNumber: step.bootstrap.epochNumber } : {}) });
      if (WAITING.has(step.bootstrap.state)) await sleep(config.pollIntervalMs);
    }
    const { client, epoch, epochNumber } = selected;
    for (;;) {
      const state = await attempt(() => client.tick());
      if (!state) continue;
      report({ phase: "mining", state, epoch, epochNumber });
      if (state === "closed" || state === "expired" || state === "paused") {
        const finished = { ...identity, epoch, epochNumber, state };
        return state === "closed"
          ? { exitCode: 0, output: { version: 1, family: "solana", status: "collected", ...finished } }
          : { exitCode: 1, output: { version: 1, family: "solana", status: "expired", reason: `epoch_${state}`,
            detail: "the selected epoch ended before its claim was collected", ...finished } };
      }
      if (WAITING.has(state)) await sleep(config.pollIntervalMs);
    }
  } catch (thrown) {
    return { exitCode: 1, output: { version: 1, family: "solana", status: "failed", reason: "mining_failed",
      detail: message(thrown), ...identity } };
  }
}

export async function runNativeWorkerCommandV1(argv: ReadonlyArray<string>): Promise<NativeWorkerCommandResultV1> {
  try {
    return await start(parseWorkerArguments(argv).config);
  } catch (thrown) {
    if (thrown instanceof Refused)
      return { exitCode: 2, output: { version: 1, family: "solana", status: "refused", reason: thrown.reason,
        detail: thrown.detail, ...thrown.fields } };
    return { exitCode: 1, output: { version: 1, family: "solana", status: "failed", reason: "preflight_failed",
      detail: message(thrown) } };
  }
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const result = await runNativeWorkerCommandV1(process.argv.slice(2));
  process.stdout.write(JSON.stringify(result.output) + "\n");
  process.exitCode = result.exitCode;
}
