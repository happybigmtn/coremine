// The Solana mining worker: one command, one config file, one JSON status document.
// Before anything is signed it runs a mandatory preflight (local inputs, genesis,
// deployment admission, signer possession, fee cap and balance against budget),
// then mines epoch after epoch (start or seed, prove, collect, clean up), one journey
// directory per epoch, and resumes a killed run where it stopped. `stop` (or SIGTERM)
// ends a running worker between steps, terminating any native miner it started;
// `status` reports the current epochs, totals and budget left. Before each new epoch the
// worker checks the fee cap and funds again, and it starts no epoch they cannot cover.
import { parseArgs } from "node:util";
import { access, constants, lstat, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import {
  address,
  appendTransactionMessageInstructions,
  compileTransaction,
  createKeyPairSignerFromBytes,
  createTransactionMessage,
  getBase64Decoder,
  setTransactionMessageFeePayer,
  setTransactionMessageLifetimeUsingBlockhash,
  type Address,
  type KeyPairSigner,
  type TransactionMessageBytesBase64,
} from "@solana/kit";
import { Program } from "@anchor-lang/core";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import { getSetComputeUnitLimitInstruction, getSetComputeUnitPriceInstruction } from "@solana-program/compute-budget";
import {
  copyNativeDeploymentAdmissionV1,
  NativeAdmittedDeploymentV1,
  openNativeMiningV1,
  type NativeDeploymentAdmissionV1,
} from "./native-client.js";
import { NativeBudgetRefusal, type NativeRpc } from "./transactions.js";
import { createWorkerRpc, WORKER_RPC_RETRY } from "./rpc.js";
import { EPOCH_TRANSACTIONS as NATIVE_EPOCH_TRANSACTIONS } from "./native-constants.js";
import { CheckpointFile, JourneyLockedError, type JourneyLease, type TransactionJournal } from "./checkpoint.js";
import { fetchSysvarClock } from "@solana/sysvars";
import { PROGRAM } from "./admitted-deployment.js";
import { advanceModeFromEnv } from "./advance-planner.js";
import { loadClaimCostInputs, quoteCadence, quoteCadenceOptions } from "./claim-cost.js";
import { createClaimCostReader, claimEpochAddress, helperTerms, readClaimJournalProfile } from "./claim-cost-reader.js";
import { decodeCadenceState, parseCadence, type CadenceConfig } from "./cadence.js";
import { CadenceRecordReader, type CadenceApi } from "./cadence-record.js";
import { WorkerCadence, runWorkerCadenceRound, type CadenceWorkerState, type CadenceCandidate } from "./worker-cadence.js";

const U64_MAX = (1n << 64n) - 1n;
/** Transactions of one measured direct epoch journey (native-constants.ts, from the IDL:
 * start, seed, commitment, the proof phase's begin, uploads, verifier steps and admission,
 * collection and the three-close rent cleanup). Each is capped by the per-transaction fee cap. */
export const EPOCH_TRANSACTIONS = BigInt(NATIVE_EPOCH_TRANSACTIONS);
/** The largest compute budget one transaction may request. */
const MAXIMUM_COMPUTE_UNITS = 1_400_000;
/** Consecutive failed steps before the worker stops with `mining_failed`. A busy endpoint is
 * not a failed step: the transport waits it out (WORKER_RPC_RETRY), the one layer that retries
 * busy answers. */
const RETRIES = 10;
/** How long `stop` waits for a running worker to finish its step and exit. */
const STOP_TIMEOUT_MS = 120_000;

export interface NativeWorkerStatusV1 {
  version: 1;
  family: "solana";
  status: "refused" | "failed" | "stopped" | "paused" | "running";
  reason?: string;
  detail?: string;
  [field: string]: unknown;
}
export interface NativeWorkerCommandResultV1 { exitCode: 0 | 1 | 2; output: NativeWorkerStatusV1 }

interface NativeWorkerConfigV1 {
  cadence?: CadenceConfig;
  cadenceApi?: CadenceApi;
  rpcUrls: readonly [string, string];
  keypairPath: string;
  currency: Address;
  recipient: Address;
  payer?: Address;
  deploymentManifest: string;
  budget: { maximumFeeLamports: bigint; maximumRentLamports: bigint; reserveLamports: bigint;
    maximumPriorityMicroLamports: bigint };
  minerExecutable: string;
  stateRoot: string;
  pollIntervalMs: number;
  /** Stop after this many epochs of this state root have finished; absent mines until stopped. */
  epochLimit?: number;
  /** At most `requests` RPC requests per `intervalMs` over both endpoints; absent: unpaced. */
  requestBudget?: { requests: number; intervalMs: number };
}

/** A refusal before any transaction is signed: `reason` is a stable code. */
class Refused extends Error {
  constructor(readonly reason: string, readonly detail: string, readonly fields: Record<string, unknown> = {}) {
    super(detail);
  }
}

const USAGE = "usage: worker.ts start|resume|status|stop|quote --config <file>";
type WorkerAction = "start" | "resume" | "status" | "stop" | "quote";
const ACTIONS: ReadonlyArray<string> = ["start", "resume", "status", "stop", "quote"];
function parseWorkerArguments(argv: ReadonlyArray<string>): { action: WorkerAction; config: string } {
  let parsed;
  try {
    parsed = parseArgs({ args: Array.from(argv), options: { config: { type: "string" } },
      strict: true, allowPositionals: true, tokens: true });
  } catch { throw new Refused("invalid_arguments", USAGE); }
  const flags = parsed.tokens.filter((token) => token.kind === "option");
  const action = parsed.positionals[0] as WorkerAction;
  if (parsed.positionals.length !== 1 || !ACTIONS.includes(action) || flags.length !== 1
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
  const config = record(value, CONFIG_FIELDS, ["payer", "pollIntervalMs", "epochLimit", "requestBudget", "cadence", "cadenceApi"]);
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
  let requestBudget: NativeWorkerConfigV1["requestBudget"];
  let cadence: CadenceConfig | undefined;
  try { if (config.cadence !== undefined) cadence = parseCadence(config.cadence); }
  catch (error) { throw invalid(message(error)); }
  let cadenceApi: CadenceApi | undefined;
  if (config.cadenceApi !== undefined) {
    const api = typeof config.cadenceApi === "string" ? { url: config.cadenceApi } : record(config.cadenceApi, ["url"], ["cluster", "site"]);
    if (typeof api.url !== "string") throw invalid("cadenceApi.url must be a URL");
    let url: URL;
    try { url = new URL(api.url); } catch { throw invalid("cadenceApi.url must be a URL"); }
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash
      || api.url.endsWith("/")) throw invalid("cadenceApi.url must be an http(s) endpoint without credentials or query");
    const site = "site" in api ? api.site : "native-worker";
    if (typeof site !== "string" || !site || /[\r\n]/.test(site))
      throw invalid("cadenceApi site is invalid");
    cadenceApi = { url: api.url, site };
  }
  if (config.requestBudget !== undefined) {
    const item = record(config.requestBudget, ["requests", "intervalMs"]);
    const requests = decimal(item.requests, "requestBudget.requests", 1_000_000n);
    const intervalMs = decimal(item.intervalMs, "requestBudget.intervalMs", 3_600_000n);
    if (requests === 0n || intervalMs === 0n) throw invalid("requestBudget must be positive requests per positive milliseconds");
    requestBudget = { requests: Number(requests), intervalMs: Number(intervalMs) };
  }
  const recipient = addressField("recipient");
  return {
    rpcUrls: [urls[0] as string, urls[1] as string], keypairPath: local("keypairPath"),
    currency: addressField("currency"), recipient,
    ...(config.payer === undefined ? {} : { payer: addressField("payer") }),
    deploymentManifest: local("deploymentManifest"), budget: parsedBudget,
    minerExecutable: local("minerExecutable"), stateRoot: local("stateRoot"), pollIntervalMs: Number(poll),
    ...(epochLimit === undefined ? {} : { epochLimit: Number(epochLimit) }),
    ...(requestBudget ? { requestBudget } : {}),
    ...(cadence ? { cadence } : {}), ...(cadenceApi ? { cadenceApi } : {}),
  };
}

const privateToUser = (stat: Awaited<ReturnType<typeof lstat>>) =>
  stat.uid === process.getuid?.() && (Number(stat.mode) & 0o077) === 0;

/** Reads a Solana CLI keypair file (64-byte JSON array) only when it is private to this user. */
export async function loadSigner(path: string): Promise<KeyPairSigner> {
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
  /** The run's admitted deployment: every journey reads and admits through it. */
  deployment: NativeAdmittedDeploymentV1;
  rpc: NativeRpc;
  genesis: string;
  report: Record<string, string>;
}

/** Admits the deployment once for the run. The transports wait out busy endpoints until
 * `stop` aborts. */
async function chainPreflight(config: NativeWorkerConfigV1, signer: KeyPairSigner,
  manifest: NativeDeploymentAdmissionV1, stop: AbortSignal): Promise<Preflight> {
  const [first, second] = config.rpcUrls.map((url) => createWorkerRpc(url, WORKER_RPC_RETRY, stop));
  const deployment = NativeAdmittedDeploymentV1.create({ rpc: first!,
    boundaryRpcs: [{ identity: config.rpcUrls[0], rpc: first! }, { identity: config.rpcUrls[1], rpc: second! }],
    currency: config.currency, deploymentAdmission: manifest, signal: stop,
    ...(config.requestBudget ? { requestBudget: config.requestBudget } : {}) });
  const rpc = deployment.rpc;
  const rpcs = [rpc, deployment.boundaryRpcs[1].rpc];
  let genesis: Array<string>;
  try { genesis = await Promise.all(rpcs.map((item) => item.getGenesisHash().send())); }
  catch { throw new Refused("rpc_unavailable", "an RPC endpoint did not answer getGenesisHash"); }
  if (genesis[0] !== genesis[1]) throw new Refused("rpc_genesis_disagrees", "the two RPC endpoints serve different chains");
  if (genesis[0] !== manifest.genesis)
    throw new Refused("genesis_mismatch", "the RPC chain is not the deployment manifest's chain",
      { rpcGenesis: genesis[0], manifestGenesis: manifest.genesis });
  let admitted: bigint;
  try {
    admitted = (await deployment.admit()).slot;
  } catch (thrown) { throw new Refused("deployment_not_admitted", message(thrown)); }
  const budget = await checkEpochBudget(rpc, config, signer.address);
  return { deployment, rpc, genesis: genesis[0]!, report: { genesis: genesis[0]!, admittedSlot: admitted.toString(),
    ...budget } };
}

/** The funds one more epoch may need: every transaction of a direct journey at the fee cap,
 * the rent cap and the reserve. */
const epochRequirement = (config: NativeWorkerConfigV1) =>
  EPOCH_TRANSACTIONS * config.budget.maximumFeeLamports + config.budget.maximumRentLamports
    + config.budget.reserveLamports;

/** The check before the first and every later epoch: the fee of a one-signer transaction at
 * the full compute limit and the priority cap (which bounds every worker transaction) must fit
 * the per-transaction fee cap, and the payer must hold one epoch's requirement. */
async function checkEpochBudget(rpc: NativeRpc, config: NativeWorkerConfigV1, payer: Address) {
  let fee: bigint | null;
  try {
    const { value: lifetime } = await rpc.getLatestBlockhash({ commitment: "finalized" }).send();
    const compiled = compileTransaction(appendTransactionMessageInstructions([
      getSetComputeUnitLimitInstruction({ units: MAXIMUM_COMPUTE_UNITS }),
      getSetComputeUnitPriceInstruction({ microLamports: config.budget.maximumPriorityMicroLamports }),
    ], setTransactionMessageLifetimeUsingBlockhash(lifetime,
      setTransactionMessageFeePayer(payer, createTransactionMessage({ version: 0 })))));
    fee = (await rpc.getFeeForMessage(getBase64Decoder().decode(compiled.messageBytes) as TransactionMessageBytesBase64,
      { commitment: "finalized" }).send()).value;
  } catch { throw new Refused("rpc_unavailable", "the RPC endpoint did not quote a transaction fee"); }
  if (fee === null) throw new Refused("rpc_unavailable", "the RPC endpoint did not quote a transaction fee");
  if (fee > config.budget.maximumFeeLamports)
    throw new Refused("fee_cap_exceeded", "a transaction at the priority cap costs more than the per-transaction fee cap",
      { feeLamports: fee.toString(), maximumFeeLamports: config.budget.maximumFeeLamports.toString() });
  let balance: bigint;
  try { balance = (await rpc.getBalance(payer, { commitment: "finalized" }).send()).value; }
  catch { throw new Refused("rpc_unavailable", "the RPC endpoint did not report the payer balance"); }
  const required = epochRequirement(config);
  if (balance < required)
    throw new Refused("insufficient_funds", "the payer cannot cover one epoch's fees at the fee cap, the rent cap and the reserve",
      { payer, balanceLamports: balance.toString(), requiredLamports: required.toString() });
  return { feeLamports: fee.toString(), balanceLamports: balance.toString(), requiredLamports: required.toString() };
}

/** One finished epoch journey of this state root. */
interface NativeWorkerEpochV1 { journey: string; epoch: Address; epochNumber: string; outcome: "collected" | "expired" }
/** The worker state file. Each journey directory (journeys/0001, 0002, ...) mines exactly one
 * epoch, and its own journals make a restarted journey continue from its last durable step.
 * This file records which journeys are open and which have finished; a journey moves from
 * `active` to `epochs` only after it has finished. */
interface NativeWorkerStateV1 extends TransactionJournal, CadenceWorkerState {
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
  if (state.cadence !== undefined) {
    try { decodeCadenceState(state.cadence); } catch { throw invalid(); }
  }
  if (state.recordSequence !== undefined && state.recordSequence !== null
    && (typeof state.recordSequence !== "string" || !/^[1-9][0-9]*$/.test(state.recordSequence))) throw invalid();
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

/** A stop request for the worker holding this state root; `stop` writes it and the worker
 * polls for it. A new start or resume clears one left for an earlier worker. */
const STOP_REQUEST = "stop-request-v1.json";

function workerStore(stateRoot: string) {
  return new CheckpointFile<NativeWorkerStateV1>(stateRoot, { filename: WORKER_STATE, decode: decodeWorkerState,
    initial: (bound) => ({ version: 1, binding: bound, kind: "native-worker-v1", next: 1, active: [], epochs: [],
      completedActions: [] }) });
}

/** Takes the state root's lock, or returns undefined while a live worker holds it. */
async function tryLock(store: CheckpointFile<NativeWorkerStateV1>): Promise<JourneyLease | undefined> {
  try { return await store.lock(); } catch (thrown) {
    if (thrown instanceof JourneyLockedError) return undefined;
    throw new Refused("state_root_unsafe", `the state root cannot be locked: ${message(thrown)}`);
  }
}

/** Holds the state root for this process (released when it exits, even on SIGKILL) and loads
 * its worker state, creating it on a first start. `resume` requires one left by an earlier start. */
async function openWorkerState(config: NativeWorkerConfigV1, binding: string, action: "start" | "resume") {
  const store = workerStore(config.stateRoot);
  const release = await tryLock(store);
  if (!release) throw new Refused("state_root_locked", "another worker holds the state root");
  try {
    const exists = await lstat(join(config.stateRoot, WORKER_STATE)).then(() => true, () => false);
    if (!exists && action === "resume")
      throw new Refused("no_worker_state", "the state root holds no worker state to resume; use start");
    const state = await store.load(binding);
    if (!exists) await store.save(state);
    await rm(join(config.stateRoot, STOP_REQUEST), { force: true });
    return { store, state, release };
  } catch (thrown) {
    await release();
    throw thrown;
  }
}

/** Journey states that wait on the chain (a slot, a deadline or finality) and send nothing.
 * "committed" waits out the work window once the commitment has landed: up to the whole
 * window, which must not be spent polling back to back. */
const WAITING = new Set(["pending", "committed", "waiting-start", "waiting-starting-block", "waiting-starting-hash",
  "waiting-boundary", "waiting-finality", "cadence-wait"]);
/** Whether a journey in `observed` only waited on the chain this round; the worker sleeps
 * pollIntervalMs after a round in which every journey did. */
export const waitsOnChain = (observed: string) => WAITING.has(observed);
/** Per-transaction states; progress reports the others once each. */
const QUIET = new Set(["pending", "submitted"]);
const sleep = (milliseconds: number) => new Promise((done) => setTimeout(done, milliseconds));

function createCadenceController(config: NativeWorkerConfigV1, state: CadenceWorkerState, rpc: NativeRpc,
  boundaryRpc: NativeRpc, payer: Address, genesis: string, save: () => Promise<void>, readOnly = false) {
  const program = new Program<Solana>(idl as Solana, { rpc });
  const candidate = async (selectedStart?: bigint): Promise<CadenceCandidate> => {
    const [{ data: currency }, clock] = await Promise.all([
      program.account.nativeCurrency.fetch(config.currency, { commitment: "confirmed" }),
      fetchSysvarClock(rpc, { commitment: "confirmed" }),
    ]);
    const latest = currency.latestEpoch > 0n ? await program.account.nativeEpoch.fetchNullable(
      await claimEpochAddress(config.currency, currency.latestEpoch), { commitment: "confirmed" }) : null;
    const current = latest?.exists ? latest.data : null;
    const start = selectedStart ?? (current && current.commitDeadline - clock.unixTimestamp > 120n
      ? current.startTime : clock.unixTimestamp);
    const proofDeadline = current && current.startTime === start ? current.proofDeadline : start + currency.workWindow + currency.proofWindow;
    return { now: clock.unixTimestamp, start, proofDeadline,
      commitDeadline: current?.commitDeadline ?? start + currency.workWindow,
      helper: payer === config.recipient ? null : await helperTerms(rpc, config.currency, config.recipient, payer) };
  };
  const server = config.cadenceApi ? new CadenceRecordReader({ api: config.cadenceApi,
    genesis, program: PROGRAM, currency: config.currency, recipient: config.recipient,
    helperExists: async (helper) => {
      const observations = await Promise.all([rpc, boundaryRpc].map((provider) =>
        helperTerms(provider, config.currency, config.recipient, helper).then((terms) => terms !== null)));
      if (observations[0] !== observations[1]) throw new Error("cadence helper RPC providers disagree");
      return observations[0]!;
    } },
    config.stateRoot, fetch, undefined, !readOnly) : undefined;
  return new WorkerCadence({ genesis, currency: config.currency, recipient: config.recipient,
    config: config.cadence, stateRoot: config.stateRoot, state, save, candidate, server, selfPaying: payer === config.recipient });
}
async function start(action: "start" | "resume", configPath: string): Promise<NativeWorkerCommandResultV1> {
  // SIGTERM or SIGINT, like a `stop` request, ends the run after the current step.
  const stopping = new AbortController();
  const onSignal = () => stopping.abort();
  process.on("SIGTERM", onSignal);
  process.on("SIGINT", onSignal);
  try { return await mine(action, configPath, stopping); }
  finally {
    process.off("SIGTERM", onSignal);
    process.off("SIGINT", onSignal);
  }
}

async function mine(action: "start" | "resume", configPath: string, stopping: AbortController):
  Promise<NativeWorkerCommandResultV1> {
  const config = await loadConfig(configPath);
  const signer = await loadSigner(config.keypairPath);
  if (config.payer !== undefined && signer.address !== config.payer)
    throw new Refused("payer_mismatch", "the keypair's public key differs from the configured payer");
  await checkMiner(config.minerExecutable);
  const existing = await checkStateRoot(config.stateRoot);
  const manifest = await loadManifest(config.deploymentManifest, config.currency);
  if (!existing && action === "resume")
    throw new Refused("no_worker_state", "the state root holds no worker state to resume; use start");
  const binding = workerBinding(config, signer.address, manifest);
  // An existing state root is held and checked before any RPC; a new one is created after preflight.
  let worker = existing ? await openWorkerState(config, binding, action) : undefined;
  let preflight: Preflight;
  try { preflight = await chainPreflight(config, signer, manifest, stopping.signal); }
  catch (thrown) {
    await worker?.release();
    // A stop while preflight waited out a busy endpoint is a stop, not a refusal.
    if (stopping.signal.aborted)
      return { exitCode: 0, output: { version: 1, family: "solana", status: "stopped", reason: "stop_requested",
        currency: config.currency, recipient: config.recipient, payer: signer.address, stateRoot: config.stateRoot } };
    throw thrown;
  }
  const identity = { currency: config.currency, recipient: config.recipient, payer: signer.address,
    stateRoot: config.stateRoot, preflight: preflight.report };
  const failed = (thrown: unknown): NativeWorkerCommandResultV1 => ({ exitCode: 1, output: { version: 1,
    family: "solana", status: "failed", reason: "mining_failed", detail: message(thrown), ...identity } });
  try { worker ??= await openWorkerState(config, binding, action); }
  catch (thrown) { if (thrown instanceof Refused) throw thrown; return failed(thrown); }
  const { store, state, release } = worker;
  const cadence = createCadenceController(config, state, preflight.rpc, preflight.deployment.boundaryRpcs[1].rpc,
    signer.address, preflight.genesis, () => store.save(state));
  // A `stop` request is a file in the held state root; finding it ends the run like SIGTERM.
  const watcher = setInterval(() => {
    lstat(join(config.stateRoot, STOP_REQUEST)).then(() => stopping.abort(), () => undefined);
  }, Math.min(Math.max(config.pollIntervalMs, 50), 1000));
  watcher.unref();
  const options = (journey: string) => ({ deployment: preflight.deployment, rpc: preflight.deployment.rpc,
    boundaryRpcs: preflight.deployment.boundaryRpcs, signer,
    currency: config.currency, recipient: config.recipient, directory: join(config.stateRoot, "journeys", journey),
    expectedGenesis: preflight.genesis, minerExecutable: config.minerExecutable,
    maximumPriorityMicroLamports: config.budget.maximumPriorityMicroLamports,
    miningBudget: { maximumFeeLamports: config.budget.maximumFeeLamports,
      maximumRentLamports: config.budget.maximumRentLamports, reserveLamports: config.budget.reserveLamports },
    recoverRent: true, cleanupMode: "atomic-direct-v1" as const,
    admitEpoch: (start: bigint) => cadence.allows(start),
    onEpochSelected: (start: bigint, epoch: Address) => cadence.selected(start, epoch),
    abortSignal: stopping.signal });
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
      // A stop interrupted this step (it terminated the miner); the journals resume it later.
      if (stopping.signal.aborted) return undefined;
      // The fee cap or the funds do not allow this journey's next transaction: nothing was
      // signed, and the journey resumes once the budget or the balance allows it.
      if (thrown instanceof NativeBudgetRefusal)
        throw new Refused(thrown.reason, thrown.message, { journey: journey.name });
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
  /** Why no new epoch may start now: the same fee cap and funds check as preflight. Open
   * journeys still finish; the check repeats each round, so restored funds resume new epochs. */
  let refusing: Refused | undefined;
  let admissionError: string | undefined;
  const mayOpen = async () => {
    try {
      await checkEpochBudget(preflight.rpc, config, signer.address);
      refusing = undefined;
      return true;
    } catch (thrown) {
      if (!(thrown instanceof Refused) || thrown.reason === "rpc_unavailable") return false;
      if (refusing?.reason !== thrown.reason)
        process.stderr.write(`${JSON.stringify({ refusing: { reason: thrown.reason, detail: thrown.detail,
          ...thrown.fields } })}\n`);
      refusing = thrown;
      return false;
    }
  };
  const finished = () => ({ ...identity, epochs: state.epochs, active: state.active,
    rpcRequests: preflight.deployment.requests, ...(cadence.enabled ? { cadence: cadence.status() } : {}) });
  try {
    // Journeys overlap: once the newest one has its proof admitted and only waits for the
    // proof deadline to collect, the next epoch's journey opens. The worker state changes
    // only when a journey opens or finishes, so a kill at any point resumes every open one.
    for (;;) {
      if (stopping.signal.aborted)
        return { exitCode: 0, output: { version: 1, family: "solana", status: "stopped", reason: "stop_requested",
          ...finished() } };
      if (state.active.length === 0 && limited(state.epochs.length))
        return { exitCode: 0, output: { version: 1, family: "solana", status: "stopped", reason: "epoch_limit_reached",
          ...finished() } };
      const newest = state.active.at(-1);
      const round = runWorkerCadenceRound(state, {
        openNew: !limited(state.epochs.length + state.active.length)
          && (newest === undefined || journeys.get(newest)?.observed === "waiting-finality"),
        allows: async () => {
          const allowed = await cadence.allows();
          admissionError = undefined;
          if (!allowed) { refusing = undefined; return false; }
          return mayOpen();
        }, admissionError: (thrown) => {
          const detail = message(thrown);
          if (admissionError !== detail)
            process.stderr.write(`${JSON.stringify({ admission_deferred: { detail } })}\n`);
          admissionError = detail;
          refusing = undefined;
        }, save: () => store.save(state), step, stopped: () => stopping.signal.aborted,
      });
      let waiting = true;
      for await (const event of round) {
        if (event.kind === "admission") {
          if (state.active.length === 0 && refusing)
            return { exitCode: 2, output: { version: 1, family: "solana", status: "refused", reason: refusing.reason,
              detail: refusing.detail, ...refusing.fields, ...finished() } };
          continue;
        }
        const { name, observed } = event;
        if (observed === undefined || waitsOnChain(observed)) continue;
        waiting = false;
        const selected = journeys.get(name)?.selected;
        if (!selected || (observed !== "closed" && observed !== "expired" && observed !== "paused")) continue;
        if (observed === "paused")
          return { exitCode: 2, output: { version: 1, family: "solana", status: "paused", reason: "journey_paused",
            detail: "a journey was paused by journey control; resume it before resuming the worker",
            ...identity, journey: name, epoch: selected.epoch, epochNumber: selected.epochNumber, epochs: state.epochs } };
        // An expired epoch (for example after a long outage) is recorded and mining moves on.
        const record: NativeWorkerEpochV1 = { journey: name, epoch: selected.epoch, epochNumber: selected.epochNumber,
          outcome: observed === "closed" ? "collected" : "expired" };
        state.active = state.active.filter((item) => item !== name);
        state.epochs.push(record);
        await store.save(state);
        journeys.delete(name);
        process.stderr.write(`${JSON.stringify({ epoch_finished: record, rpcRequests: preflight.deployment.requests })}\n`);
      }
      if (waiting && !stopping.signal.aborted) await sleep(state.active.length > 0
        ? config.pollIntervalMs : cadence.sleepMilliseconds(config.pollIntervalMs));
    }
  } catch (thrown) {
    if (thrown instanceof Refused)
      return { exitCode: 2, output: { version: 1, family: "solana", status: "refused", reason: thrown.reason,
        detail: thrown.detail, ...thrown.fields, ...finished() } };
    return failed(thrown);
  } finally {
    clearInterval(watcher);
    await release();
  }
}

interface JournalRead { completedActions: Array<string>; failedActions?: Array<string>; feeLamports?: string;
  pending?: { signature?: unknown } }
/** A journal's committed and landed failed actions and fees, read as is (journals are replaced by
 * atomic rename). */
async function readJournal(path: string): Promise<JournalRead | undefined> {
  let text: string;
  try { text = await readFile(path, "utf8"); } catch (thrown) {
    if (thrown instanceof Error && "code" in thrown && thrown.code === "ENOENT") return undefined;
    throw thrown;
  }
  const journal = JSON.parse(text) as JournalRead;
  if (!Array.isArray(journal.completedActions)
    || (journal.failedActions !== undefined && !Array.isArray(journal.failedActions))
    || (journal.feeLamports !== undefined && !/^(0|[1-9][0-9]*)$/.test(String(journal.feeLamports))))
    throw new Error(`invalid journal ${path}`);
  return journal;
}

/** One journey's selected epoch and what its journals committed. */
async function readJourney(stateRoot: string, name: string) {
  const directory = join(stateRoot, "journeys", name);
  const selection = await readFile(join(directory, "active-epoch-v1.json"), "utf8")
    .then((text) => (JSON.parse(text) as { selected?: { epoch: string; number: string } }).selected, () => undefined);
  let transactions = 0, failedTransactions = 0, feeLamports = 0n;
  // Sent but not yet journaled: such a transaction may have landed, and its fee is not counted yet.
  const pendingSignatures: Array<string> = [];
  for (const journal of await Promise.all([join(directory, "bootstrap", "epoch-bootstrap-v1.json"),
    join(directory, "mining", "journey.json")].map(readJournal))) {
    if (!journal) continue;
    transactions += journal.completedActions.length;
    failedTransactions += journal.failedActions?.length ?? 0;
    feeLamports += BigInt(journal.feeLamports ?? "0");
    if (journal.pending !== undefined && typeof journal.pending.signature === "string")
      pendingSignatures.push(journal.pending.signature);
  }
  return { journey: name, ...(selection ? { epoch: selection.epoch, epochNumber: selection.number } : {}),
    transactions, failedTransactions, feeLamports, pending: pendingSignatures.length > 0, pendingSignatures };
}

const jsonNumbers = (value: Record<string, unknown>): Record<string, unknown> => JSON.parse(JSON.stringify(value,
  (_, item: unknown) => typeof item === "bigint" ? item.toString() : item));

async function workerCost(config: NativeWorkerConfigV1, rpc: NativeRpc, genesis: string,
  payer: Address, state?: NativeWorkerStateV1, programHash?: string) {
  const profile = await readClaimJournalProfile(config.stateRoot,
    state ? [...state.epochs.map((epoch) => epoch.journey), ...state.active] : []);
  const reader = createClaimCostReader({ rpc, network: genesis === "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG" ? "devnet" : "mainnet-beta",
    currency: config.currency, recipient: config.recipient, payer,
    minedEpochs: () => new Set([...(state?.epochs.filter((epoch) => epoch.outcome === "collected").map((epoch) => epoch.epochNumber) ?? []),
      ...profile.minedEpochs]), starterFraction: async () => profile.starterFraction });
  const program = new Program<Solana>(idl as Solana, { rpc });
  const { data: currency } = await program.account.nativeCurrency.fetch(config.currency, { commitment: "confirmed" });
  const [inputs, now] = await Promise.all([loadClaimCostInputs(reader, { mode: advanceModeFromEnv(),
    capMicroLamports: config.budget.maximumPriorityMicroLamports, workWindow: Number(currency.workWindow),
    proofWindow: Number(currency.proofWindow), sequentialWorkSeconds: Math.min(120, Number(currency.workWindow)), seedFinalitySeconds: 30,
    nonAdvanceComputeUnits: profile.nonAdvanceComputeUnits, latestEpoch: currency.latestEpoch, programHash }), reader.nowSeconds()]);
  const cadenceState: CadenceWorkerState = structuredClone(state ?? {});
  const cadence = createCadenceController(config, cadenceState, rpc, createWorkerRpc(config.rpcUrls[1]),
    payer, genesis, async () => {}, true);
  const cadenceStatus = await cadence.snapshot(now);
  const scheduleState = decodeCadenceState(cadenceState.cadence);
  const schedule = { now, phase: scheduleState.phase, state: scheduleState };
  const costQuote = quoteCadence(inputs, scheduleState.setting, schedule);
  const terms = payer === config.recipient ? null : await helperTerms(rpc, config.currency, config.recipient, payer);
  const remaining = terms ? terms.maxClaims > terms.used ? terms.maxClaims - terms.used : 0n : null;
  return jsonNumbers({ cadence: cadenceStatus, costQuote,
    cadenceOptions: quoteCadenceOptions(inputs, schedule), costInputs: inputs,
    ...(terms ? { helperQuota: { ...terms, remaining, estimatedDaysRemaining:
      costQuote.claimsPerDay > 0 ? Number(remaining) / costQuote.claimsPerDay : null } } : {}),
    measured: { lambda: inputs.lamportsPerSignature, p: inputs.priority.effectiveMicroLamports,
      rent: inputs.rent.refundablePerClaimLamports, B: inputs.reward.nextEpochBudget,
      claimantMean: inputs.reward.meanClaimants, T: inputs.txs.total } });
}

/** Public account reads only: no signer is loaded and no miner or journey is opened. */
async function quote(configPath: string): Promise<NativeWorkerCommandResultV1> {
  const config = await loadConfig(configPath);
  const manifest = await loadManifest(config.deploymentManifest, config.currency);
  const rpc = createWorkerRpc(config.rpcUrls[0]);
  const genesis = await rpc.getGenesisHash().send();
  if (genesis !== manifest.genesis) throw new Refused("genesis_mismatch", "quote RPC differs from the deployment manifest");
  const payer = config.payer ?? config.recipient;
  let state: NativeWorkerStateV1 | undefined;
  if (await checkStateRoot(config.stateRoot)) {
    try {
      const text = await readFile(join(config.stateRoot, WORKER_STATE), "utf8");
      state = decodeWorkerState(text, workerBinding(config, payer, manifest));
    } catch (error) { if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) throw error; }
  }
  const result = await workerCost(config, rpc, genesis, payer, state, manifest.programs.mining.codeSha256);
  return { exitCode: 0, output: { version: 1, family: "solana", status: "stopped", action: "quote",
    currency: config.currency, recipient: config.recipient, payer, ...result } };
}

/** Reports the state root's epochs, totals and budget left, whether or not a worker runs. */
async function status(configPath: string): Promise<NativeWorkerCommandResultV1> {
  const config = await loadConfig(configPath);
  const signer = await loadSigner(config.keypairPath);
  const manifest = await loadManifest(config.deploymentManifest, config.currency);
  const none = () => new Refused("no_worker_state", "the state root holds no worker state; use start");
  if (!await checkStateRoot(config.stateRoot)) throw none();
  const binding = workerBinding(config, signer.address, manifest);
  // A running worker replaces its state file by atomic rename, so it is read as is; an idle
  // state root is held while it is read.
  const release = await tryLock(workerStore(config.stateRoot));
  let state: NativeWorkerStateV1;
  let journeys: Array<Awaited<ReturnType<typeof readJourney>>>;
  try {
    const text = await readFile(join(config.stateRoot, WORKER_STATE), "utf8").catch(() => undefined);
    if (text === undefined) throw none();
    state = decodeWorkerState(text, binding);
    journeys = await Promise.all([...state.epochs.map((epoch) => epoch.journey), ...state.active]
      .map((name) => readJourney(config.stateRoot, name)));
  } finally { await release?.(); }
  const fees = journeys.reduce((total, journey) => total + journey.feeLamports, 0n);
  const totals: Record<string, unknown> = {
    epochsCollected: state.epochs.filter((epoch) => epoch.outcome === "collected").length,
    epochsExpired: state.epochs.filter((epoch) => epoch.outcome === "expired").length,
    transactions: journeys.reduce((total, journey) => total + journey.transactions, 0),
    // Landed transactions whose instructions failed: each paid its fee, which feeLamports includes.
    failedTransactions: journeys.reduce((total, journey) => total + journey.failedTransactions, 0),
    feeLamports: fees.toString(),
  };
  const active = journeys.filter((journey) => state.active.includes(journey.journey))
    .map(({ feeLamports, ...journey }) => ({ ...journey, feeLamports: feeLamports.toString() }));
  // Rewards and the balance come from finalized chain state: each collected claim minted its
  // epoch's budget divided by that epoch's claim count. Anyone may close a fully collected
  // epoch's account, so an epoch whose account is gone is named instead of summed, and the
  // budget is reported whatever the reward reads give.
  let chain: Record<string, unknown> = {};
  const rpc = createWorkerRpc(config.rpcUrls[0]);
  const program = new Program<Solana>(idl as Solana, { rpc });
  let rewards = 0n;
  const unavailable: Array<string> = [];
  const errors: Array<string> = [];
  for (const epoch of state.epochs.filter((item) => item.outcome === "collected")) {
    let read;
    try { read = await program.account.nativeEpoch.fetchNullable(epoch.epoch, { commitment: "finalized" }); }
    catch (thrown) { errors.push(message(thrown)); break; }
    if (read.exists) rewards += read.data.budget / read.data.count;
    else unavailable.push(epoch.epochNumber);
  }
  if (errors.length === 0) {
    if (unavailable.length === 0) totals.rewardTokens = rewards.toString();
    else totals.rewardsUnavailable = unavailable;
  }
  try {
    const balance = (await rpc.getBalance(signer.address, { commitment: "finalized" }).send()).value;
    const required = epochRequirement(config);
    chain.budget = { balanceLamports: balance.toString(), reserveLamports: config.budget.reserveLamports.toString(),
      budgetLeftLamports: (balance > config.budget.reserveLamports ? balance - config.budget.reserveLamports : 0n).toString(),
      epochRequirementLamports: required.toString(), newEpochFunded: balance >= required };
  } catch (thrown) { errors.push(message(thrown)); }
  try {
    const quote = await workerCost(config, rpc, manifest.genesis, signer.address, state, manifest.programs.mining.codeSha256);
    chain = { ...chain, ...quote };
  } catch (thrown) { chain.costQuoteError = message(thrown); }
  if (errors.length > 0) chain = { ...chain, chainError: errors[0] };
  return { exitCode: 0, output: { version: 1, family: "solana", status: release ? "stopped" : "running",
    currency: config.currency, recipient: config.recipient, payer: signer.address, stateRoot: config.stateRoot,
    currentEpoch: active.at(-1) ?? null, active, epochs: state.epochs, totals, ...chain } };
}

/** Asks the worker holding the state root to stop and waits until it has exited. */
async function stop(configPath: string): Promise<NativeWorkerCommandResultV1> {
  const config = await loadConfig(configPath);
  const stopped = (reason: string): NativeWorkerCommandResultV1 => ({ exitCode: 0, output: { version: 1,
    family: "solana", status: "stopped", reason, stateRoot: config.stateRoot } });
  if (!await checkStateRoot(config.stateRoot)) return stopped("not_running");
  const store = workerStore(config.stateRoot);
  const request = join(config.stateRoot, STOP_REQUEST);
  const deadline = Date.now() + STOP_TIMEOUT_MS;
  let requested = false;
  for (;;) {
    const release = await tryLock(store);
    if (release) {
      try { await rm(request, { force: true }); } finally { await release(); }
      return stopped(requested ? "stop_requested" : "not_running");
    }
    // Written again on every round, in case a newer worker started and cleared it.
    await writeFile(request, JSON.stringify({ version: 1, requestedAt: new Date().toISOString() }), { mode: 0o600 });
    requested = true;
    if (Date.now() > deadline)
      return { exitCode: 1, output: { version: 1, family: "solana", status: "failed", reason: "stop_timeout",
        detail: "the worker did not exit; its stop request stays in place", stateRoot: config.stateRoot } };
    await sleep(100);
  }
}

/** Refusals that waiting cures: an endpoint that did not answer, or a state root held for a
 * moment by `status`, `stop` or a worker that is exiting. */
const TRANSIENT_REFUSALS: ReadonlySet<string> = new Set(["rpc_unavailable", "state_root_locked"]);

/** The exit code of a result, for systemd (deploy/coremine-worker.service restarts exit 1 and
 * leaves exit 2 stopped): 0 for a requested stop or a report, 1 for a failure or a transient
 * refusal, 2 for a refusal an operator must resolve and for a journey paused by journey control. */
export function workerExitCode(output: NativeWorkerStatusV1): 0 | 1 | 2 {
  if (output.status === "failed") return 1;
  if (output.status === "paused") return 2;
  if (output.status === "refused") return TRANSIENT_REFUSALS.has(String(output.reason)) ? 1 : 2;
  return 0;
}

/** Runs one worker command. The exitCode the steps below write is advisory: workerExitCode
 * decides the one returned. */
export async function runNativeWorkerCommandV1(argv: ReadonlyArray<string>): Promise<NativeWorkerCommandResultV1> {
  const result = await runCommand(argv);
  return { exitCode: workerExitCode(result.output), output: result.output };
}

async function runCommand(argv: ReadonlyArray<string>): Promise<NativeWorkerCommandResultV1> {
  try {
    const { action, config } = parseWorkerArguments(argv);
    if (action === "status") return await status(config);
    if (action === "stop") return await stop(config);
    if (action === "quote") return await quote(config);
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
