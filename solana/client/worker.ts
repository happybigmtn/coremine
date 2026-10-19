// The Solana mining worker: one command, one config file, one JSON status document.
// Before anything is signed it runs a mandatory preflight (local inputs, genesis,
// deployment admission, signer possession, fee cap and balance against budget),
// then mines epoch after epoch (start or seed, prove, collect, clean up), one journey
// directory per epoch, and resumes a killed run where it stopped.
import { parseArgs } from "node:util";
import { access, constants, lstat, readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { createHash } from "node:crypto";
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
import { CheckpointFile, JourneyLockedError, type JourneyLease, type TransactionJournal } from "./checkpoint.js";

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
  status: "refused" | "failed" | "stopped" | "paused";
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
  /** Stop after this many epochs of this state root have finished; absent mines until stopped. */
  epochLimit?: number;
}

/** A refusal before any transaction is signed: `reason` is a stable code. */
class Refused extends Error {
  constructor(readonly reason: string, readonly detail: string, readonly fields: Record<string, unknown> = {}) {
    super(detail);
  }
}

const USAGE = "usage: worker.ts start|resume --config <file>";
type WorkerAction = "start" | "resume";
function parseWorkerArguments(argv: ReadonlyArray<string>): { action: WorkerAction; config: string } {
  let parsed;
  try {
    parsed = parseArgs({ args: Array.from(argv), options: { config: { type: "string" } },
      strict: true, allowPositionals: true, tokens: true });
  } catch { throw new Refused("invalid_arguments", USAGE); }
  const flags = parsed.tokens.filter((token) => token.kind === "option");
  const action = parsed.positionals[0];
  if (parsed.positionals.length !== 1 || (action !== "start" && action !== "resume") || flags.length !== 1
    || typeof parsed.values.config !== "string" || parsed.tokens.some((token) => token.kind === "option-terminator"))
    throw new Refused("invalid_arguments", USAGE);
  return { action, config: parsed.values.config };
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
  const config = record(value, CONFIG_FIELDS, ["pollIntervalMs", "epochLimit"]);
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
  const epochLimit = config.epochLimit === undefined ? undefined
    : decimal(config.epochLimit, "epochLimit", 1_000_000_000n);
  if (epochLimit === 0n) throw invalid("epochLimit must be positive");
  return {
    rpcUrls: [urls[0] as string, urls[1] as string], keypairPath: local("keypairPath"),
    currency: addressField("currency"), recipient: addressField("recipient"),
    deploymentManifest: local("deploymentManifest"), budget: parsedBudget,
    minerExecutable: local("minerExecutable"), stateRoot: local("stateRoot"), pollIntervalMs: Number(poll),
    ...(epochLimit === undefined ? {} : { epochLimit: Number(epochLimit) }),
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
async function checkStateRoot(path: string): Promise<boolean> {
  let stat;
  try { stat = await lstat(path); } catch (thrown) {
    if (thrown instanceof Error && "code" in thrown && thrown.code === "ENOENT") {
      const parent = await lstat(dirname(path)).catch(() => undefined);
      if (!parent?.isDirectory()) throw new Refused("state_root_unsafe", "the state root's parent directory is missing");
      return false;
    }
    throw new Refused("state_root_unsafe", "the state root cannot be inspected");
  }
  if (stat.isSymbolicLink() || !stat.isDirectory() || !privateToUser(stat))
    throw new Refused("state_root_unsafe", "the state root must be a directory owned by this user with mode 0700 or stricter");
  return true;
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

/** One finished epoch journey of this state root. */
interface NativeWorkerEpochV1 { journey: string; epoch: Address; epochNumber: string; outcome: "collected" | "expired" }
/** The worker state file. Each journey directory (journeys/0001, 0002, ...) mines exactly one
 * epoch, and its own journals make a restarted journey continue from its last durable step.
 * This file records which journeys are open and which have finished; a journey moves from
 * `active` to `epochs` only after it has finished. */
interface NativeWorkerStateV1 extends TransactionJournal {
  version: 1;
  binding: string;
  kind: "native-worker-v1";
  /** The number of the next journey directory to open. */
  next: number;
  /** Open journeys, oldest first. */
  active: Array<string>;
  epochs: Array<NativeWorkerEpochV1>;
}
const WORKER_STATE = "worker-state-v1.json";
const journeyName = (journey: number) => journey.toString().padStart(4, "0");

/** Everything the per-epoch journals bind: a state root mines for one miner and policy only. */
function workerBinding(config: NativeWorkerConfigV1, payer: Address, manifest: NativeDeploymentAdmissionV1) {
  return createHash("sha256").update(JSON.stringify({ kind: "native-worker-v1", currency: config.currency,
    recipient: config.recipient, payer, deploymentAdmission: manifest, budget: config.budget },
  (_, value: unknown) => typeof value === "bigint" ? value.toString() : value)).digest("hex");
}

function decodeWorkerState(text: string, binding: string): NativeWorkerStateV1 {
  const invalid = () => new Refused("invalid_worker_state", "the worker state file is not a version 1 worker state");
  let parsed: unknown;
  try { parsed = JSON.parse(text); } catch { throw invalid(); }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) throw invalid();
  const state = parsed as Record<string, unknown>;
  if (state.version !== 1 || state.kind !== "native-worker-v1") throw invalid();
  if (state.binding !== binding)
    throw new Refused("state_root_mismatch",
      "the state root belongs to another currency, payer, recipient, deployment manifest or budget");
  const { epochs, active, next } = state;
  if (!Number.isSafeInteger(next) || Number(next) < 1 || !Array.isArray(epochs) || !Array.isArray(active)
    || !Array.isArray(state.completedActions) || state.completedActions.length !== 0
    || state.pending !== undefined || state.failure !== undefined
    || active.some((item: unknown) => typeof item !== "string")
    || epochs.some((item: unknown) => {
      if (typeof item !== "object" || item === null) return true;
      const epoch = item as Record<string, unknown>;
      return Object.keys(epoch).sort().join(" ") !== "epoch epochNumber journey outcome"
        || typeof epoch.journey !== "string" || typeof epoch.epoch !== "string"
        || typeof epoch.epochNumber !== "string" || !/^[1-9][0-9]*$/.test(epoch.epochNumber)
        || (epoch.outcome !== "collected" && epoch.outcome !== "expired");
    }))
    throw invalid();
  // Every journey opened so far is either still active or finished, exactly once.
  const opened = [...(active as Array<string>), ...(epochs as Array<NativeWorkerEpochV1>).map((epoch) => epoch.journey)];
  const expected = Array.from({ length: Number(next) - 1 }, (_, index) => journeyName(index + 1));
  if (opened.length !== expected.length || [...opened].sort().join(" ") !== expected.join(" ")) throw invalid();
  return state as unknown as NativeWorkerStateV1;
}

/** Holds the state root for this process (released when it exits, even on SIGKILL) and loads
 * its worker state, creating it on a first start. `resume` requires one left by an earlier start. */
async function openWorkerState(config: NativeWorkerConfigV1, binding: string, action: WorkerAction) {
  const store = new CheckpointFile<NativeWorkerStateV1>(config.stateRoot, { filename: WORKER_STATE,
    decode: decodeWorkerState,
    initial: (bound) => ({ version: 1, binding: bound, kind: "native-worker-v1", next: 1, active: [], epochs: [],
      completedActions: [] }) });
  let release: JourneyLease;
  try { release = await store.lock(); } catch (thrown) {
    throw new Refused("state_root_locked", `another worker holds the state root: ${message(thrown)}`);
  }
  try {
    const exists = await lstat(join(config.stateRoot, WORKER_STATE)).then(() => true, () => false);
    if (!exists && action === "resume")
      throw new Refused("no_worker_state", "the state root holds no worker state to resume; use start");
    const state = await store.load(binding);
    if (!exists) await store.save(state);
    return { store, state, release };
  } catch (thrown) {
    await release();
    throw thrown;
  }
}

const WAITING = new Set(["pending", "waiting-start", "waiting-starting-block", "waiting-starting-hash",
  "waiting-boundary", "waiting-finality"]);
/** Per-transaction states; progress reports the others once each. */
const QUIET = new Set(["pending", "submitted"]);
const sleep = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));
async function start(action: WorkerAction, configPath: string): Promise<NativeWorkerCommandResultV1> {
  const config = await loadConfig(configPath);
  const signer = await loadSigner(config.keypairPath);
  await checkMiner(config.minerExecutable);
  const existing = await checkStateRoot(config.stateRoot);
  const manifest = await loadManifest(config.deploymentManifest, config.currency);
  if (!existing && action === "resume")
    throw new Refused("no_worker_state", "the state root holds no worker state to resume; use start");
  const binding = workerBinding(config, signer.address, manifest);
  // An existing state root is held and checked before any RPC; a new one is created after preflight.
  let worker = existing ? await openWorkerState(config, binding, action) : undefined;
  const preflight = await chainPreflight(config, signer, manifest).catch(async (thrown: unknown) => {
    await worker?.release();
    throw thrown;
  });
  const identity = { currency: config.currency, recipient: config.recipient, payer: signer.address,
    stateRoot: config.stateRoot, preflight: preflight.report };
  const failed = (thrown: unknown): NativeWorkerCommandResultV1 => ({ exitCode: 1, output: { version: 1,
    family: "solana", status: "failed", reason: "mining_failed", detail: message(thrown), ...identity } });
  try { worker ??= await openWorkerState(config, binding, action); }
  catch (thrown) { if (thrown instanceof Refused) throw thrown; return failed(thrown); }
  const { store, state, release } = worker;
  const options = (journey: string) => ({ rpc: preflight.rpc, boundaryRpcs: preflight.boundaryRpcs, signer,
    currency: config.currency, recipient: config.recipient, directory: join(config.stateRoot, "journeys", journey),
    expectedGenesis: preflight.genesis, minerExecutable: config.minerExecutable,
    maximumPriorityMicroLamports: config.budget.maximumPriorityMicroLamports,
    miningBudget: { maximumFeeLamports: config.budget.maximumFeeLamports,
      maximumRentLamports: config.budget.maximumRentLamports, reserveLamports: config.budget.reserveLamports },
    deploymentAdmission: manifest, recoverRent: true, cleanupMode: "atomic-direct-v1" as const });
  type Opened = Extract<Awaited<ReturnType<typeof openNativeMiningV1>>, { phase: "mining" }>;
  /** What this process knows about an open journey; its journals hold the durable part. */
  interface Journey { name: string; selected?: Opened; observed?: string; failures: number; previous: string }
  const journeys = new Map<string, Journey>();
  const report = (journey: Journey, observed: Record<string, string>) => {
    const line = JSON.stringify(observed);
    if (line !== journey.previous && !QUIET.has(observed.state ?? ""))
      process.stderr.write(`${JSON.stringify({ progress: observed })}\n`);
    journey.previous = line;
  };
  // Every step rereads chain state and its journal, so a transient observation
  // (a slot moving between two providers' reads, a lagging endpoint) is retried.
  // A retained failure repeats on every attempt and ends the run.
  const attempt = async <T>(journey: Journey, step: () => Promise<T>): Promise<T | undefined> => {
    try {
      const value = await step();
      journey.failures = 0;
      return value;
    } catch (thrown) {
      // A miner child that outlived a killed worker holds its journey until it exits; wait
      // for it rather than counting it as a failed step.
      if (thrown instanceof JourneyLockedError) {
        report(journey, { journey: journey.name, state: "waiting-journey-lease" });
        return undefined;
      }
      if (++journey.failures >= RETRIES) throw thrown;
      process.stderr.write(`${JSON.stringify({ retry: { attempt: journey.failures, detail: message(thrown) } })}\n`);
      return undefined;
    }
  };
  /** One bootstrap step or one mining tick of a journey: its observed state, or undefined
   * after a retried failure. */
  const step = async (name: string): Promise<string | undefined> => {
    const journey = journeys.get(name) ?? { name, failures: 0, previous: "" };
    journeys.set(name, journey);
    if (!journey.selected) {
      const opened = await attempt(journey, () => openNativeMiningV1(options(name)));
      if (!opened) return undefined;
      if (opened.phase === "bootstrap") {
        report(journey, { phase: "bootstrap", journey: name, state: opened.bootstrap.state,
          ...(opened.bootstrap.epochNumber ? { epochNumber: opened.bootstrap.epochNumber } : {}) });
        return opened.bootstrap.state;
      }
      // Bootstrap only selects an epoch whose commitment window is still open, so no two
      // journeys share one; this guard keeps that so if the selection rules ever change.
      if ([...journeys].some(([other, item]) => other !== name && item.selected?.epoch === opened.epoch)
        || state.epochs.some((item) => item.epoch === opened.epoch))
        throw new Error(`journey ${name} selected epoch ${opened.epochNumber}, which another journey holds`);
      journey.selected = opened;
    }
    const { client, epoch, epochNumber } = journey.selected;
    const observed = await attempt(journey, () => client.tick());
    if (observed === undefined) return undefined;
    journey.observed = observed;
    report(journey, { phase: "mining", journey: name, state: observed, epoch, epochNumber });
    return observed;
  };
  const limited = (count: number) => config.epochLimit !== undefined && count >= config.epochLimit;
  try {
    // Journeys overlap: once the newest one has its proof admitted and only waits for the
    // proof deadline to collect, the next epoch's journey opens. The worker state changes
    // only when a journey opens or finishes, so a kill at any point resumes every open one.
    for (;;) {
      if (state.active.length === 0 && limited(state.epochs.length))
        return { exitCode: 0, output: { version: 1, family: "solana", status: "stopped", reason: "epoch_limit_reached",
          ...identity, epochs: state.epochs } };
      const newest = state.active.at(-1);
      if (!limited(state.epochs.length + state.active.length)
        && (newest === undefined || journeys.get(newest)?.observed === "waiting-finality")) {
        state.active.push(journeyName(state.next));
        state.next += 1;
        await store.save(state);
      }
      let waiting = true;
      for (const name of [...state.active]) {
        const observed = await step(name);
        if (observed === undefined || WAITING.has(observed)) continue;
        waiting = false;
        const selected = journeys.get(name)?.selected;
        if (!selected || (observed !== "closed" && observed !== "expired" && observed !== "paused")) continue;
        if (observed === "paused")
          return { exitCode: 1, output: { version: 1, family: "solana", status: "paused", reason: "journey_paused",
            detail: "a journey was paused by journey control; resume it before resuming the worker",
            ...identity, journey: name, epoch: selected.epoch, epochNumber: selected.epochNumber, epochs: state.epochs } };
        // An expired epoch (for example after a long outage) is recorded and mining moves on.
        const record: NativeWorkerEpochV1 = { journey: name, epoch: selected.epoch, epochNumber: selected.epochNumber,
          outcome: observed === "closed" ? "collected" : "expired" };
        state.active = state.active.filter((item) => item !== name);
        state.epochs.push(record);
        await store.save(state);
        journeys.delete(name);
        process.stderr.write(`${JSON.stringify({ epoch_finished: record })}\n`);
      }
      if (waiting) await sleep(config.pollIntervalMs);
    }
  } catch (thrown) {
    return failed(thrown);
  } finally {
    await release();
  }
}

export async function runNativeWorkerCommandV1(argv: ReadonlyArray<string>): Promise<NativeWorkerCommandResultV1> {
  try {
    const { action, config } = parseWorkerArguments(argv);
    return await start(action, config);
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
