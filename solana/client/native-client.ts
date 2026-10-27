import { airdropMinorUnitsV3 } from "./airdrop-v3.js";
import { copyNativeAggregatePlanV1, nativeAggregateBindingV1, prepareNativeAggregateV1, type NativeAggregatePlanV1 } from "./aggregate-v1.js";
import { deriveNativeRootV1, deriveNativeRootPathV1, nativeRootPathBindingV1, buildNativeRootPathWritesV1 } from "./root-v1.js";
import { buildNativeTipConsentV1 } from "./tip-v1.js";
import { createHash } from "node:crypto";
import { epochRaceWonByAnotherV1 } from "./refusals.js";
import { advanceModeFromEnv, nextAdvanceStep } from "./advance-planner.js";
import { NATIVE_PROOF_BYTES, NATIVE_PROOF_STEP_COMPUTE_UNITS, NATIVE_PROOF_UPLOAD_BYTES } from "./native-constants.js";
import { CLEANUP_ACCOUNT_TYPES, CLOSE_ACTIONS, cleanupAccountsV1, journeyKindV1, nextCloseV1,
  type NativeCleanupAccountV1, type NativeJourneyKindV1 } from "./cleanup.js";
import { PROGRAM, TOKEN_GATE, NativeAdmittedDeploymentV1, immutableCurrencyConfigurationV1, immutableEpochHashV1,
  nativeDeploymentCurrencyHashV1,
  decodeMiningAccountV1, readFencedAccountsV1, readNativeSnapshotV1, type NativeDeploymentAdmissionV1, type NativeSnapshotV1,
  type NativeSnapshotRequestV1 } from "./admitted-deployment.js";
import { join } from "node:path";
import { lstat } from "node:fs/promises";
import gateIdl from "../idl/token-gate.json" with { type: "json" };
import type { CoremineTokenGate } from "../idl/token-gate.js";
import { Program, type IdlAccounts } from "@anchor-lang/core";
import {
  address,
  assertIsSignatureBytes,
  getPublicKeyFromAddress,
  verifySignature,
  isOffCurveAddress,
  createSignableMessage,
  isMessagePartialSigner,
  getAddressEncoder,
  getBase58Decoder,
  getBase58Encoder,
  getProgramDerivedAddress,
  getU64Encoder,
  getU64Decoder,
  getBase64Encoder,
  getCompiledTransactionMessageDecoder,
  getTransactionDecoder,
  getArrayDecoder,
  getStructDecoder,
  getBlockhashDecoder,
  type Address,
  type Instruction,
  type TransactionSigner,
  type TransactionPartialSigner,
} from "@solana/kit";
import { fetchSysvarClock } from "@solana/sysvars";
import { keccak_256 } from "@noble/hashes/sha3.js";
import idl from "../idl/coremine.json" with { type: "json" };
import type { Solana } from "../idl/coremine.js";
import {
  CheckpointStore,
  CheckpointFile,
  decodeCheckpoint,
  type JourneyCheckpoint,
  type JourneyLease,
} from "./checkpoint.js";
import {
  NativeMiner,
  textField,
  type MiningStatement,
  type FinalizedBoundary,
} from "./miner.js";
import { getCreateAssociatedTokenIdempotentInstruction, getMintSize, getTokenSize } from "@solana-program/token";
import { buildNativeTipAdmissionInstructionsV1, deriveNativeTipV1, nativeTipAuthorizationHashV1 } from "./tip-v1.js";
import { buildNativePdaRootTipHandoffV1, type NativePdaRootTipAccountsV1 } from "./pda-root-tip-v1.js";
import { buildNativePdaTipHandoffV1, deriveNativePdaTipConsentV1 } from "./pda-tip-v1.js";
import { deriveNativePdaWorkConsentV1, type NativePdaWorkerAuthorizationV1 } from "./pda-prework-v1.js";
import {
  DurableTransactions,
  NativeBudgetRefusal,
  assertNativeBudgetSigner,
  SimulationRefused,
  type NativeRpc,
  type NativeSubmissionBudget,
} from "./transactions.js";

export { PROGRAM, TOKEN_GATE, copyNativeDeploymentAdmissionV1, nativeDeploymentCurrencyHashV1,
  NativeAdmittedDeploymentV1, type NativeDeploymentAdmissionV1 } from "./admitted-deployment.js";
const INSTRUCTIONS = address("Sysvar1nstructions1111111111111111111111111");
const SLOT_HASHES = address("SysvarS1otHashes111111111111111111111111111");
const SYSTEM = address("11111111111111111111111111111111");
const ASSOCIATED = address("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");
const addrBytes = (a: Address) => new Uint8Array(getAddressEncoder().encode(a));
export { epochRaceWonByAnotherV1, landedRefusalV1, nativeRefusalV1, refusalReactionV1,
  type NativeRefusalReactionV1, type NativeRefusalV1 } from "./refusals.js";
const hex = (a: Uint8Array) => Buffer.from(a).toString("hex");
const raw = (a: string) =>
  new Uint8Array(Buffer.from(a.replace(/^0x/, ""), "hex"));
const concat = (...values: Array<Uint8Array>) =>
  new Uint8Array(Buffer.concat(values));
const utf8 = (a: string) => new TextEncoder().encode(a);
type Currency = IdlAccounts<Solana>["nativeCurrency"];
/** The epoch a cleanup needs: its account, or for a closed epoch only its number. */
type CleanupEpoch = Epoch | { number: bigint };
/** A cleanup-ladder account the journey still holds, as decoded. */
type HeldAccount = { address: Address; data: Record<string, unknown> };
type Epoch = IdlAccounts<Solana>["nativeEpoch"];
/** Pure supplied-data comparison. This performs no RPC, filesystem or signer operation. */
export function validateNativeStartupDataV1(manifest: unknown, observations: unknown) {
  const result = { version: 1, family: "solana", ready_to_mine: false,
    runtime_admission: "pending", pending_checks: ["live_rpc_and_deployment_admission",
      "signer_possession_and_consent", "live_funds_fees_and_refundable_rent",
      "private_filesystem", "work_window_feasibility_and_worker_lifecycle"] };
  let code = "invalid_manifest";
  try {
    const record = (value: unknown, keys: string): Record<string, unknown> => {
      if (typeof value !== "object" || value === null || Array.isArray(value)
        || Object.keys(value).sort().join(" ") !== keys.split(" ").sort().join(" "))
        throw new Error("shape");
      if (Object.getPrototypeOf(value) !== Object.prototype) throw new Error("plain JSON object");
      return value as Record<string, unknown>;
    };
    const integer = (value: unknown): bigint => {
      if (typeof value !== "string" || value.length > 20) throw new Error("integer");
      return airdropMinorUnitsV3(value, 0);
    };
    const account = (value: unknown) => {
      if (typeof value !== "string") throw new Error("address");
      return address(value);
    };
    const hash = (value: unknown) => {
      if (typeof value !== "string" || !/^0x[0-9a-f]{64}$/.test(value)) throw new Error("hash");
    };
    const fields = "genesis miningProgram tokenGateProgram currency mint tokenProgram payer signer recipient miningProgramCodeSha256 tokenGateCodeSha256 decimals epochBudget squarings primalityRounds workWindow proofWindow";
    const offered = record(manifest, "version mode " + fields + " maximumTransactionFee maximumLifecycleFee");
    if (offered.version !== 1 || offered.mode !== "independent-native") throw new Error("version or mode");
    for (const key of ["genesis", "miningProgram", "tokenGateProgram", "currency", "mint", "tokenProgram", "payer", "signer", "recipient"])
      account(offered[key]);
    if (offered.miningProgram !== PROGRAM || offered.tokenGateProgram !== TOKEN_GATE) {
      code = "unsupported_client_programs";
      throw new Error("programs");
    }
    code = "invalid_manifest";
    if (offered.tokenProgram !== "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
      && offered.tokenProgram !== "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb") throw new Error("token program");
    if (offered.payer !== offered.signer || offered.currency === offered.mint || offered.recipient === SYSTEM)
      throw new Error("identity");
    hash(offered.miningProgramCodeSha256); hash(offered.tokenGateCodeSha256);
    if (typeof offered.decimals !== "number") throw new Error("decimals");
    airdropMinorUnitsV3(0n, offered.decimals);
    for (const key of ["epochBudget", "squarings", "workWindow", "proofWindow"])
      if (integer(offered[key]) === 0n) throw new Error("positive configuration");
    for (const key of ["squarings", "workWindow", "proofWindow"])
      if (integer(offered[key]) > (1n << 63n) - 1n) throw new Error("native signed64 domain");
    if (integer(offered.workWindow) + integer(offered.proofWindow) > (1n << 63n) - 1n)
      throw new Error("native deadline addition");
    if (integer(offered.primalityRounds) !== 64n) throw new Error("full primality");
    const txCap = integer(offered.maximumTransactionFee), totalCap = integer(offered.maximumLifecycleFee);
    if (txCap === 0n || txCap > totalCap) throw new Error("fee caps");
    code = "invalid_observations";
    const observed = record(observations, fields + " financials directory");
    for (const key of fields.split(" "))
      if (typeof observed[key] !== typeof offered[key] || observed[key] !== offered[key])
        throw new Error("binding");
    code = "invalid_financials";
    const financials = record(observed.financials, "balance refundableRent reserve transactionFee lifecycleFee");
    const balance = integer(financials.balance), rent = integer(financials.refundableRent);
    const reserve = integer(financials.reserve), txFee = integer(financials.transactionFee);
    const totalFee = integer(financials.lifecycleFee), needed = rent + reserve + totalFee;
    if (needed > (1n << 64n) - 1n || txFee === 0n || txFee > totalFee) throw new Error("financial bounds");
    code = "fee_cap_exceeded";
    if (txFee > txCap || totalFee > totalCap) throw new Error("cap");
    code = "insufficient_supplied_balance";
    if (balance < needed) throw new Error("balance");
    code = "unsafe_supplied_directory";
    const directory = record(observed.directory, "exists isDirectory absolute ownerMatches symlink mode");
    for (const key of ["exists", "isDirectory", "absolute", "ownerMatches"])
      if (directory[key] !== true) throw new Error("directory metadata");
    if (directory.symlink !== false || directory.mode !== 0o700) throw new Error("permissions");
  } catch {
    return { ...result, supplied_data: "refused", refusals: [code] };
  }
  const refusals: Array<string> = [];
  return { ...result, supplied_data: "consistent", refusals };
}

export type { NativeExecutablePinV1 } from "./executable-pin.js";
/** A snapshot in the shape of an Anchor fetchAndContext of the currency. */
function snapshotContext(view: NativeSnapshotV1) {
  return { context: { slot: view.slot }, account: { data: view.currency } };
}
/** One finite admission over freshly created transports: no verified code is kept between
 * calls. A run keeps one NativeAdmittedDeploymentV1 instead. */
export async function admitNativeDeploymentV1(options: { rpc: NativeRpc; boundaryRpcs: NativeClientOptions["boundaryRpcs"];
  currency: Address; deploymentAdmission: NativeDeploymentAdmissionV1 }, minimumContextSlot: bigint = 0n) {
  const admitted = await NativeAdmittedDeploymentV1.create(options).admit(minimumContextSlot);
  return { minimumContextSlot: admitted.slot, ready_to_mine: false as const };
}
/** The session the options name, or (with only pins) one for this call. Its transports and
 * pins replace the options' own, so every request is the session's. */
function admittedOptions<T extends { rpc: NativeRpc; boundaryRpcs?: NativeClientOptions["boundaryRpcs"]; currency: Address;
  deploymentAdmission?: NativeDeploymentAdmissionV1; deployment?: NativeAdmittedDeploymentV1 }>(options: T): T {
  let deployment = options.deployment;
  if (!deployment && options.deploymentAdmission) {
    if (!options.boundaryRpcs) throw new Error("Deployment admission boundary providers are missing");
    deployment = NativeAdmittedDeploymentV1.create({ rpc: options.rpc, boundaryRpcs: options.boundaryRpcs,
      currency: options.currency, deploymentAdmission: options.deploymentAdmission });
  }
  if (!deployment) return options;
  if (deployment.currency !== options.currency) throw new Error("Deployment admission currency pin differs");
  return Object.freeze({ ...options, deployment, rpc: deployment.rpc, boundaryRpcs: deployment.boundaryRpcs,
    deploymentAdmission: deployment.pins });
}

export type ClientState =
  | "committed"
  | "waiting-boundary"
  | "submitted"
  | "pending"
  | "verified"
  | "admitted"
  | "waiting-finality"
  | "collected"
  | "closed"
  | "expired"
  | "paused";
export interface NativePaidTipPlanV1 {
  amount: bigint;
  payee: Address | null;
  /** Actual recipient signature over the published complete native consent. */
  detachedConsent?: Uint8Array;
  /** Explicit program authorization; separate checkpoint wire, never fake key bytes. */
  pdaAuthorization?: NativePdaWorkerAuthorizationV1;
}
export interface NativeClientOptions {
  rpc: NativeRpc;
  boundaryRpcs: readonly [
    { identity: string; rpc: NativeRpc },
    { identity: string; rpc: NativeRpc },
  ];
  signer: TransactionSigner;
  currency: Address;
  epoch: Address;
  recipient: Address;
  directory: string;
  minerExecutable: string;
  maximumPriorityMicroLamports: bigint;
  /** Optional per-transaction policy; separate immutable journey binding. */
  miningBudget?: NativeMiningBudgetV1;
  /** Opt-in actual finalized deployment observation; absent keeps legacy behavior. */
  deploymentAdmission?: NativeDeploymentAdmissionV1;
  recoverRent?: boolean;
  /** Optional atomic cleanup of one direct zero-tip journey, after final collection.
   * Independent cleanup remains the default and the unsigned-refusal fallback. */
  cleanupMode?: "independent" | "atomic-direct-v1";
  paidTip?: NativePaidTipPlanV1;
  aggregate?: NativeAggregatePlanV1;
  /** Aborting it stops a running native miner (its whole process group) and fails that step;
   * the journey's journals resume it later. */
  abortSignal?: AbortSignal;
  /** The run's admitted deployment; replaces `rpc`, `boundaryRpcs` and `deploymentAdmission`.
   * Without it, `deploymentAdmission` makes a deployment for this client alone. */
  deployment?: NativeAdmittedDeploymentV1;
}
export interface NativeMiningBudgetV1 {
  maximumFeeLamports: bigint;
  maximumRentLamports: bigint;
  reserveLamports: bigint;
}
function immutableMiningBudgetOptions(options: NativeClientOptions): NativeClientOptions {
  const supplied = options.miningBudget;
  if (supplied === undefined) return options;
  options = { ...options, miningBudget: supplied };
  if (typeof supplied !== "object" || supplied === null || Array.isArray(supplied)
    || Object.keys(supplied).sort().join(" ") !== "maximumFeeLamports maximumRentLamports reserveLamports")
    throw new Error("Mining budget fields differ");
  const budget = { maximumFeeLamports: supplied.maximumFeeLamports,
    maximumRentLamports: supplied.maximumRentLamports, reserveLamports: supplied.reserveLamports };
  if (Object.values(budget).some((value) => typeof value !== "bigint" || value < 0n || value > (1n << 64n) - 1n)
    || budget.maximumFeeLamports === 0n)
    throw new Error("Mining budget must contain a positive fee cap and native u64 rent/reserve limits");
  if (typeof options.maximumPriorityMicroLamports !== "bigint" || options.maximumPriorityMicroLamports < 0n
    || options.maximumPriorityMicroLamports > (1n << 64n) - 1n)
    throw new Error("Budgeted mining priority cap must be native u64 micro-lamports");
  assertNativeBudgetSigner(options.signer);
  if (options.paidTip?.pdaAuthorization)
    throw new Error("Budgeted PDA controller debit is unbounded; no pre-work admission");
  return Object.freeze({ ...options, miningBudget: Object.freeze({
    maximumFeeLamports: budget.maximumFeeLamports,
    maximumRentLamports: budget.maximumRentLamports,
    reserveLamports: budget.reserveLamports,
  }) });
}
export interface NativeEpochStepOptionsV1 {
  /** Read-only admission before start/seed; omitted preserves the original behavior. */
  admitEpoch?: (start: bigint) => boolean | Promise<boolean>;
  rpc: NativeRpc;
  signer: TransactionPartialSigner;
  currency: Address;
  expectedGenesis: string;
  directory: string;
  maximumPriorityMicroLamports: bigint;
  maximumTransactionFeeLamports: bigint;
  maximumEpochRentLamports: bigint;
  balanceReserveLamports: bigint;
  deploymentAdmission?: NativeDeploymentAdmissionV1;
  boundaryRpcs?: NativeClientOptions["boundaryRpcs"];
  /** The run's admitted deployment; replaces `rpc`, `boundaryRpcs` and `deploymentAdmission`. */
  deployment?: NativeAdmittedDeploymentV1;
}
export interface NativeEpochStepResultV1 {
  state: "pending" | "waiting-start" | "waiting-starting-block" | "waiting-starting-hash" | "seeded-epoch" | "cadence-wait";
  nextAction: "refresh" | "retry-later" | "open-single-epoch";
  ready_to_mine: false;
  epoch?: Address;
  epochNumber?: string;
  minimumContextSlot: string;
}

/** One finite, journaled start/seed step. Callers provide transports; no loop or miner is started. */
export async function stepNativeEpochV1(options: NativeEpochStepOptionsV1, minimumContextSlot: bigint = 0n): Promise<NativeEpochStepResultV1> {
  if (typeof minimumContextSlot !== "bigint" || minimumContextSlot < 0n || minimumContextSlot > (1n << 64n) - 1n)
    throw new Error("Initial epoch read fence must be native u64");
  options = admittedOptions(Object.freeze({ ...options }));
  assertNativeBudgetSigner(options.signer);
  for (const value of [options.maximumPriorityMicroLamports, options.maximumTransactionFeeLamports,
      options.maximumEpochRentLamports, options.balanceReserveLamports])
    if (typeof value !== "bigint" || value < 0n || value > (1n << 64n) - 1n)
      throw new Error("Epoch fee/rent policy must contain native u64 lamports");
  if (options.maximumTransactionFeeLamports === 0n) throw new Error("Epoch transaction fee cap must be positive");
  address(options.currency); address(options.signer.address); address(options.expectedGenesis);
  const deployment = options.deployment;
  // Every signature of this step follows an admission made in this step.
  let admittedInStep = false;
  // An admission before the journal is read stands for this step's signatures only if it
  // also meets the journal's fence (checked once the journal is loaded).
  let admittedBeforeJournal: bigint | undefined;
  if (deployment?.admissionDue) {
    minimumContextSlot = (await deployment.admit(minimumContextSlot)).slot;
    admittedBeforeJournal = minimumContextSlot;
  }
  const program = new Program<Solana>(idl, { rpc: options.rpc });
  const store = new CheckpointFile<JourneyCheckpoint>(options.directory, {
    filename: "epoch-bootstrap-v1.json", decode: decodeCheckpoint,
    initial: (binding) => ({ version: 1, binding, completedActions: [] }),
  });
  const release = await store.lock();
  try {
    const first = deployment ? snapshotContext(await deployment.snapshot(minimumContextSlot))
      : await program.account.nativeCurrency.fetchAndContext(options.currency, { commitment: "finalized",
        ...(minimumContextSlot > 0n ? { minContextSlot: minimumContextSlot } : {}) });
    // An admitted deployment has read these endpoints' genesis.
    const genesis = deployment ? deployment.pins.genesis : await options.rpc.getGenesisHash().send();
    if (genesis !== options.expectedGenesis
      || hex(new Uint8Array(getBase58Encoder().encode(genesis))) !== hex(new Uint8Array(first.account.data.genesis)))
      throw new Error("Epoch caller genesis differs from immutable currency domain");
    const canonical = (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-currency"), addrBytes(first.account.data.founder), new Uint8Array(first.account.data.identity)] }))[0];
    if (canonical !== options.currency) throw new Error("Currency is not its canonical Mine PDA");
    const immutable = immutableCurrencyConfigurationV1(first.account.data);
    const binding = createHash("sha256").update(JSON.stringify({ kind: "native-epoch-bootstrap-v1", program: PROGRAM,
      currency: options.currency, genesis, payer: options.signer.address, immutable,
      ...(options.deploymentAdmission ? { deploymentAdmission: options.deploymentAdmission } : {}),
      policy: [options.maximumPriorityMicroLamports, options.maximumTransactionFeeLamports,
        options.maximumEpochRentLamports, options.balanceReserveLamports] },
      (_, value: unknown) => typeof value === "bigint" ? value.toString() : value)).digest("hex");
    const state = await store.load(binding);
    if (state.failure) throw new Error(`Retained epoch transaction failure: ${state.failure}`);
    const previous = BigInt(state.minimumContextSlot ?? "0");
    const floor = minimumContextSlot > previous ? minimumContextSlot : previous;
    admittedInStep = admittedBeforeJournal !== undefined && admittedBeforeJournal >= floor;
    state.minimumContextSlot = (first.context.slot > floor ? first.context.slot : floor).toString();
    await store.save(state);
    const result = (status: NativeEpochStepResultV1["state"], nextAction: NativeEpochStepResultV1["nextAction"],
      epoch?: Address, number?: bigint): NativeEpochStepResultV1 => ({ state: status, nextAction,
      ready_to_mine: false, minimumContextSlot: state.minimumContextSlot ?? "0", ...(epoch ? { epoch } : {}), ...(number === undefined ? {} : { epochNumber: number.toString() }) });
    const budget = (rent: bigint) => ({ maximumFeeLamports: options.maximumTransactionFeeLamports,
      additionalDebitLamports: rent, reserveLamports: options.balanceReserveLamports });
    const beforeSend = deployment ? async () => {
      if (admittedInStep) return;
      state.minimumContextSlot = (await deployment.admit(BigInt(state.minimumContextSlot ?? "0"))).slot.toString();
      admittedInStep = true;
      await store.save(state);
    } : undefined;
    const epochRent = async (): Promise<bigint> => {
      const value = await options.rpc.getMinimumBalanceForRentExemption(BigInt(program.account.nativeEpoch.size)).send();
      if (typeof value !== "bigint" || value < 0n || value > options.maximumEpochRentLamports)
        throw new Error("Actual epoch rent is unavailable or exceeds caller cap");
      return value;
    };
    if (state.pending) {
      // A start or seed another miner landed first is retired for a reread, not retained.
      const tx = new DurableTransactions(options.rpc, options.signer, store, state, options.maximumPriorityMicroLamports);
      if (await tx.reconcile(false) !== "pending") return result("pending", "refresh");
      if (options.admitEpoch) {
        const clock = await fetchSysvarClock(options.rpc, { commitment: "finalized", minContextSlot: floor });
        if (!await options.admitEpoch(clock.unixTimestamp)) return result("cadence-wait", "retry-later");
      }
      const rent = state.pending?.action.startsWith("epoch-start:") ? await epochRent() : 0n;
      await new DurableTransactions(options.rpc, options.signer, store, state,
        options.maximumPriorityMicroLamports, budget(rent), beforeSend).reconcile();
      return result("pending", "refresh");
    }
    const reads = { commitment: "finalized" as const, minContextSlot: BigInt(state.minimumContextSlot ?? "0") };
    // One fenced snapshot gives an admitted deployment's currency and Clock together.
    const view = deployment ? await deployment.snapshot(reads.minContextSlot) : undefined;
    const observed = view ? snapshotContext(view) : await program.account.nativeCurrency.fetchAndContext(options.currency, reads);
    const currency = observed.account.data;
    if (observed.context.slot < reads.minContextSlot) throw new Error("Currency reader did not meet durable fence");
    state.minimumContextSlot = observed.context.slot.toString();
    let clock = view ? view.clock! : await fetchSysvarClock(options.rpc,
      { ...reads, minContextSlot: observed.context.slot });
    if (clock.unixTimestamp < 0n || clock.slot < observed.context.slot)
      throw new Error("Native Clock is outside supported time/fence domain");
    state.minimumContextSlot = clock.slot.toString();
    const deriveEpoch = async (number: bigint) => (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-epoch"), addrBytes(options.currency), new Uint8Array(getU64Encoder().encode(number))] }))[0];
    let latest: Address = PROGRAM;
    let stored: Epoch | undefined;
    if (currency.latestEpoch > 0n) {
      latest = await deriveEpoch(currency.latestEpoch);
      if (deployment) {
        const observedEpoch = await deployment.snapshot(clock.slot, { epoch: latest });
        if (observedEpoch.currency.latestEpoch !== currency.latestEpoch || !observedEpoch.epoch)
          throw new Error("Deployment admission latest epoch changed; refresh required");
        stored = observedEpoch.epoch;
        clock = observedEpoch.clock!;
        if (clock.slot < observedEpoch.slot || clock.unixTimestamp < 0n) throw new Error("Admitted epoch Clock did not meet durable fence");
      } else {
        const epoch = await program.account.nativeEpoch.fetchAndContext(latest, { ...reads, minContextSlot: clock.slot });
        if (epoch.context.slot < clock.slot) throw new Error("Epoch reader did not meet durable fence");
        stored = epoch.account.data;
        clock = await fetchSysvarClock(options.rpc, { ...reads, minContextSlot: epoch.context.slot });
        if (clock.slot < epoch.context.slot || clock.unixTimestamp < 0n)
          throw new Error("Final epoch Clock did not meet durable fence");
      }
      if (stored.currency !== options.currency || stored.number !== currency.latestEpoch)
        throw new Error("Canonical latest epoch belongs to another currency/number");
      state.minimumContextSlot = clock.slot.toString();
      if (clock.unixTimestamp < stored.commitDeadline && new Uint8Array(stored.seed).some(Boolean)) {
        if (options.admitEpoch && !await options.admitEpoch(stored.startTime)) return result("cadence-wait", "retry-later");
        await store.save(state);
        return result("seeded-epoch", "open-single-epoch", latest, stored.number);
      }
      if (clock.unixTimestamp < stored.commitDeadline && clock.slot <= stored.startSlot) {
        await store.save(state);
        return result("waiting-starting-block", "retry-later", latest, stored.number);
      }
    } else if (clock.unixTimestamp < currency.earliestStart) {
      await store.save(state);
      return result("waiting-start", "retry-later");
    }
    let expiredStartingHash = false;
    if (stored && clock.unixTimestamp < stored.commitDeadline && clock.slot > stored.startSlot
      && !new Uint8Array(stored.seed).some(Boolean)) {
      const history = await options.rpc.getAccountInfo(SLOT_HASHES,
        { commitment: "finalized", encoding: "base64", minContextSlot: clock.slot }).send();
      const account = history.value;
      if (history.context.slot < clock.slot || !account || account.executable
        || account.owner !== address("Sysvar1111111111111111111111111111111111111")
        || account.data[1] !== "base64")
        throw new Error("Finalized canonical SlotHashes context or metadata differs");
      const data = getBase64Encoder().encode(account.data[0]);
      if (data.length < 8 || data.length > 20488 || account.space !== BigInt(data.length))
        throw new Error("Finalized SlotHashes size differs");
      // Solana's retained-history length is u64. The pinned sysvars convenience
      // decoder uses a u32 array prefix, so compose the real wire format explicitly.
      const count = getU64Decoder().decode(data);
      if (count > 512n || data.length < 8 + Number(count) * 40)
        throw new Error("Finalized SlotHashes count or entries differ");
      const entries = getArrayDecoder(getStructDecoder([
        ["slot", getU64Decoder()], ["hash", getBlockhashDecoder()],
      ]), { size: getU64Decoder() }).decode(data);
      if (entries.length !== Number(count) || entries.some((entry, index) =>
        entry.slot >= history.context.slot || (index > 0 && entries[index - 1].slot <= entry.slot)))
        throw new Error("Finalized SlotHashes contains future, duplicate or unordered entries");
      expiredStartingHash = entries.length > 0
        && !entries.some((entry) => entry.slot === stored.startSlot)
        && entries[entries.length - 1].slot > stored.startSlot;
      clock = await fetchSysvarClock(options.rpc, { ...reads, minContextSlot: history.context.slot });
      if (clock.slot < history.context.slot || clock.unixTimestamp < 0n)
        throw new Error("Finalized history Clock did not meet durable fence");
      state.minimumContextSlot = clock.slot.toString();
    }
    await store.save(state);
    const starting = !stored || clock.unixTimestamp >= stored.commitDeadline || expiredStartingHash;
    if (options.admitEpoch && !await options.admitEpoch(starting ? clock.unixTimestamp : stored!.startTime))
      return result("cadence-wait", "retry-later");
    const number = starting ? currency.latestEpoch + 1n : currency.latestEpoch;
    if (number > (1n << 64n) - 1n) throw new Error("Next epoch exceeds u64");
    const epoch = starting ? await deriveEpoch(number) : latest;
    const last = currency.lastSeededEpoch > 0n ? await deriveEpoch(currency.lastSeededEpoch) : PROGRAM;
    const instruction = starting ? program.instruction.startEpoch(number, { accounts: {
      payer: options.signer.address, currency: options.currency, epoch,
      previousEpoch: latest, lastSeededEpoch: last, slotHashes: SLOT_HASHES, systemProgram: SYSTEM,
    } }) : program.instruction.fixSeed({ accounts: { currency: options.currency, epoch, slotHashes: SLOT_HASHES } });
    try {
      await new DurableTransactions(options.rpc, options.signer, store, state, options.maximumPriorityMicroLamports,
        budget(starting ? await epochRent() : 0n), beforeSend).submit(`${starting ? "epoch-start" : "epoch-seed"}:${number}`, instruction);
    } catch (thrownObject) {
      const error = thrownObject instanceof Error ? thrownObject : new Error(`Non-Error epoch refusal: ${String(thrownObject)}`);
      const reaction = error instanceof SimulationRefused ? error.reaction : "keep";
      if (reaction === "wait-starting-hash") return result("waiting-starting-hash", "retry-later", epoch, number);
      // Another miner's start or seed can be ahead of the finalized reads, so this one already
      // fails in simulation. Wait and reread, but only when the confirmed chain shows that step;
      // otherwise the refusal stands.
      if (reaction === "lost-race") {
        // At least as new as the reads the simulation followed (an RPC pool may lag).
        const confirmed = { commitment: "confirmed" as const, minContextSlot: BigInt(state.minimumContextSlot ?? "0") };
        const now = await program.account.nativeCurrency.fetch(options.currency, confirmed);
        const seeded = starting ? undefined : await program.account.nativeEpoch.fetchNullable(epoch, confirmed)
          .then((read) => read.exists && new Uint8Array(read.data.seed).some(Boolean));
        if (epochRaceWonByAnotherV1({ starting, number }, { latestEpoch: now.data.latestEpoch, seeded }))
          return result("pending", "retry-later", epoch, number);
      }
      throw error;
    }
    // A successful/finalized start or seed call may race a competing caller or be
    // an idempotent no-op. Only a later finalized account read hands an epoch off.
    return result("pending", "refresh", epoch, number);
  } finally {
    await release();
  }
}

export interface NativeMiningStepOptionsV1 extends Omit<NativeClientOptions, "epoch" | "miningBudget"> {
  admitEpoch?: (start: bigint) => boolean | Promise<boolean>;
  /** Called after the selection journal is durable and before mining or signing. */
  onEpochSelected?: (start: bigint, epoch: Address, number: string) => void | Promise<void>;
  expectedGenesis: string;
  miningBudget: NativeMiningBudgetV1;
}
export type NativeMiningStepResultV1 =
  | { phase: "bootstrap"; bootstrap: NativeEpochStepResultV1; ready_to_mine: false }
  | { phase: "mining"; epoch: Address; epochNumber: string; state: ClientState; ready_to_mine: false };
interface NativeActiveEpochV1 {
  epoch: Address;
  number: string;
  seed: string;
  /** Retained so a worker can recover its selection even after the epoch account closes. */
  startTime?: string;
}
interface NativeSelectionCheckpointV1 extends JourneyCheckpoint {
  kind: "native-active-epoch-v1";
  selected?: NativeActiveEpochV1;
}

/** One bootstrap or mining step. Selection is permanent for this private directory. */
export async function stepNativeMiningV1(supplied: NativeMiningStepOptionsV1): Promise<NativeMiningStepResultV1> {
  const selected = await selectNativeMiningV1(supplied, (client) => client.tick());
  return selected.phase === "bootstrap" ? selected : { phase: "mining", epoch: selected.epoch,
    epochNumber: selected.epochNumber, state: selected.value, ready_to_mine: false };
}
/** One bootstrap step, or, once this directory's epoch is selected, its opened single-epoch
 * client. A long-running caller ticks that client instead of re-admitting the deployment
 * and reselecting on every step. */
export async function openNativeMiningV1(supplied: NativeMiningStepOptionsV1): Promise<
  | { phase: "bootstrap"; bootstrap: NativeEpochStepResultV1; ready_to_mine: false }
  | { phase: "mining"; epoch: Address; epochNumber: string; client: NativeMiningClient; ready_to_mine: false }> {
  const selected = await selectNativeMiningV1(supplied, async (client) => client);
  return selected.phase === "bootstrap" ? selected : { phase: "mining", epoch: selected.epoch,
    epochNumber: selected.epochNumber, client: selected.value, ready_to_mine: false };
}
async function selectNativeMiningV1<T>(supplied: NativeMiningStepOptionsV1,
  use: (client: NativeMiningClient) => Promise<T>): Promise<
  | { phase: "bootstrap"; bootstrap: NativeEpochStepResultV1; ready_to_mine: false }
  | { phase: "mining"; epoch: Address; epochNumber: string; value: T }> {
  if (!supplied.miningBudget) throw new Error("Combined native mining requires a mining budget");
  if (Object.hasOwn(supplied, "epoch")) throw new Error("Combined mining cannot override its selected epoch");
  const copied = admittedOptions(immutableMiningBudgetOptions({ ...supplied, epoch: PROGRAM,
    ...(supplied.paidTip ? { paidTip: { ...supplied.paidTip,
      ...(supplied.paidTip.detachedConsent ? { detachedConsent: Uint8Array.from(supplied.paidTip.detachedConsent) } : {}) } } : {}),
    ...(supplied.aggregate ? { aggregate: copyNativeAggregatePlanV1(supplied.aggregate) } : {}),
  }));
  assertNativeBudgetSigner(copied.signer);
  const policy = copied.miningBudget!;
  const expectedGenesis = address(supplied.expectedGenesis);
  const deployment = copied.deployment;
  const admissionFloor = deployment?.admissionDue ? (await deployment.admit()).slot : 0n;
  const program = new Program<Solana>(idl, { rpc: copied.rpc });
  const store = new CheckpointFile<NativeSelectionCheckpointV1>(copied.directory, {
    filename: "active-epoch-v1.json",
    initial: binding => ({ version: 1, binding, kind: "native-active-epoch-v1", completedActions: [] }),
    decode: (text, binding) => {
      const decoded = decodeCheckpoint(text, binding);
      if (Reflect.get(decoded, "kind") !== "native-active-epoch-v1" || decoded.pending
        || decoded.completedActions.length !== 0 || decoded.collected !== undefined || decoded.paused !== undefined)
        throw new Error("Active epoch journal shape differs; no legacy adoption");
      const selected: unknown = Reflect.get(decoded, "selected");
      if (selected !== undefined) {
        if (typeof selected !== "object" || selected === null || Array.isArray(selected)
          || Object.keys(selected).filter((key) => key !== "startTime").sort().join(" ") !== "epoch number seed"
          || !("epoch" in selected) || typeof selected.epoch !== "string"
          || !("number" in selected) || typeof selected.number !== "string" || !/^[1-9][0-9]*$/.test(selected.number)
          || BigInt(selected.number) > (1n << 64n) - 1n
          || !("seed" in selected) || typeof selected.seed !== "string" || !/^[0-9a-f]{64}$/.test(selected.seed)
          || /^0+$/.test(selected.seed))
          throw new Error("Invalid active epoch identity");
        address(selected.epoch);
        if ("startTime" in selected && (typeof selected.startTime !== "string"
          || !/^(0|[1-9][0-9]*)$/.test(selected.startTime) || selected.startTime.trim() !== selected.startTime
          || BigInt(selected.startTime) > (1n << 64n) - 1n)) throw new Error("Invalid selected epoch start time");
      }
      return decoded as NativeSelectionCheckpointV1;
    },
  });
  const release = await store.lock();
  try {
    // An admitted deployment has read these endpoints' genesis.
    const genesis = deployment ? deployment.pins.genesis : await copied.rpc.getGenesisHash().send();
    const first = deployment ? snapshotContext(await deployment.snapshot(admissionFloor))
      : await program.account.nativeCurrency.fetchAndContext(copied.currency, { commitment: "finalized" });
    if (deployment && first.context.slot < admissionFloor) throw new Error("Deployment admission currency read is stale");
    if (genesis !== expectedGenesis || hex(new Uint8Array(getBase58Encoder().encode(genesis)))
      !== hex(new Uint8Array(first.account.data.genesis)))
      throw new Error("Combined native genesis differs from immutable currency domain");
    const canonical = (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-currency"), addrBytes(first.account.data.founder), new Uint8Array(first.account.data.identity)] }))[0];
    if (canonical !== copied.currency) throw new Error("Currency is not its canonical Mine PDA");
    const configuration = immutableCurrencyConfigurationV1;
    const serialize = (value: unknown) => JSON.stringify(value,
      (_, item: unknown) => typeof item === "bigint" ? item.toString() : item);
    const immutable = serialize(configuration(first.account.data));
    const binding = createHash("sha256").update(serialize({ kind: "native-active-epoch-v1", program: PROGRAM,
      tokenGate: TOKEN_GATE, genesis, currency: copied.currency, payer: copied.signer.address, recipient: copied.recipient,
      ...(copied.deploymentAdmission ? { deploymentAdmission: copied.deploymentAdmission } : {}),
      configuration: immutable, miningBudget: policy, priorityCap: copied.maximumPriorityMicroLamports,
      recoverRent: copied.recoverRent ?? false, cleanupMode: copied.cleanupMode ?? "independent",
      aggregate: copied.aggregate ? nativeAggregateBindingV1(copied.aggregate) : null,
      paidTip: copied.paidTip ? { amount: copied.paidTip.amount, payee: copied.paidTip.payee,
        detachedConsent: copied.paidTip.detachedConsent ? hex(copied.paidTip.detachedConsent) : null } : null,
    })).digest("hex");
    const state = await store.load(binding);
    if (state.failure) throw new Error(`Retained active epoch failure: ${state.failure}`);
    let fence = BigInt(state.minimumContextSlot ?? "0");
    if (first.context.slot > fence) fence = first.context.slot;
    const retainFence = async (slot: bigint) => {
      if (slot < fence) throw new Error("Combined native reader did not meet durable fence");
      fence = slot; state.minimumContextSlot = fence.toString(); await store.save(state);
    };
    await retainFence(fence);
    let selected = state.selected;
    if (!selected) {
      try {
        await lstat(join(copied.directory, "mining"));
        throw new Error("Mining directory exists without a selected epoch; no adoption or switch");
      } catch (thrownObject) {
        if (!(thrownObject instanceof Error) || !("code" in thrownObject) || thrownObject.code !== "ENOENT")
          throw thrownObject instanceof Error ? thrownObject : new Error(String(thrownObject));
      }
      const bootstrap = await stepNativeEpochV1({ rpc: copied.rpc, signer: copied.signer, currency: copied.currency,
        expectedGenesis, directory: join(copied.directory, "bootstrap"),
        admitEpoch: supplied.admitEpoch,
        ...(deployment ? { deployment } : {}),
        maximumPriorityMicroLamports: copied.maximumPriorityMicroLamports,
        maximumTransactionFeeLamports: policy.maximumFeeLamports,
        maximumEpochRentLamports: policy.maximumRentLamports, balanceReserveLamports: policy.reserveLamports }, fence);
      const observedFence = BigInt(bootstrap.minimumContextSlot);
      await retainFence(observedFence > fence ? observedFence : fence);
      if (bootstrap.state !== "seeded-epoch") return { phase: "bootstrap", bootstrap, ready_to_mine: false };
      if (!bootstrap.epoch || !bootstrap.epochNumber) throw new Error("Seeded epoch handoff is incomplete");
      selected = { epoch: bootstrap.epoch, number: bootstrap.epochNumber, seed: "" };
    }
    const canonicalEpoch = (await getProgramDerivedAddress({ programAddress: PROGRAM,
      seeds: [utf8("native-epoch"), addrBytes(copied.currency), new Uint8Array(getU64Encoder().encode(BigInt(selected.number)))] }))[0];
    if (selected.epoch !== canonicalEpoch) throw new Error("Selected epoch is not its canonical currency/number PDA");
    // One fenced snapshot gives the selected epoch, currency and Clock. A journey already
    // selected may find its epoch closed (epochClosedV1): it is opened to finish, not refused.
    const number = BigInt(selected.number);
    const finishing = state.selected ? { epochNumber: number } : {};
    const selectedView = deployment ? await deployment.snapshot(fence, { epoch: selected.epoch, ...finishing })
      : state.selected ? await readNativeSnapshotV1(copied.rpc, copied.currency, fence,
        { epoch: selected.epoch, ...finishing, clock: false }).then((view) => view.epochClosed ? view : undefined) : undefined;
    if (selectedView?.epochClosed && state.selected) {
      await retainFence(selectedView.slot);
      if (serialize(configuration(selectedView.currency)) !== immutable)
        throw new Error("Finalized currency configuration differs");
      if (state.selected.startTime !== undefined)
        await supplied.onEpochSelected?.(BigInt(state.selected.startTime), selected.epoch, selected.number);
      const client = await NativeMiningClient.open({ ...copied, directory: join(copied.directory, "mining"),
        epoch: selected.epoch }, fence, { number, seed: raw(state.selected.seed) });
      return { phase: "mining", epoch: selected.epoch, epochNumber: selected.number, value: await use(client) };
    }
    if (selectedView && !selectedView.epoch) throw new Error("Admitted selected epoch is missing");
    const epoch = selectedView ? { context: { slot: selectedView.slot }, account: { data: selectedView.epoch! } }
      : await program.account.nativeEpoch.fetchAndContext(selected.epoch, { commitment: "finalized", minContextSlot: fence });
    await retainFence(epoch.context.slot);
    const seed = hex(new Uint8Array(epoch.account.data.seed));
    if (epoch.account.data.currency !== copied.currency || epoch.account.data.number !== BigInt(selected.number)
      || /^0+$/.test(seed) || (state.selected && seed !== state.selected.seed)
      || (state.selected?.startTime !== undefined && BigInt(state.selected.startTime) !== epoch.account.data.startTime))
      throw new Error("Finalized selected epoch domain or seed differs");
    const currency = selectedView ? snapshotContext(selectedView)
      : await program.account.nativeCurrency.fetchAndContext(copied.currency, { commitment: "finalized", minContextSlot: fence });
    await retainFence(currency.context.slot);
    if (serialize(configuration(currency.account.data)) !== immutable)
      throw new Error("Finalized currency configuration differs");
    if (!state.selected) {
      const clock = selectedView ? selectedView.clock!
        : await fetchSysvarClock(copied.rpc, { commitment: "finalized", minContextSlot: fence });
      await retainFence(clock.slot);
      if (clock.unixTimestamp < 0n || clock.unixTimestamp >= epoch.account.data.commitDeadline
        || currency.account.data.latestEpoch !== epoch.account.data.number)
        return { phase: "bootstrap", bootstrap: { state: "pending", nextAction: "refresh", ready_to_mine: false,
          minimumContextSlot: fence.toString() }, ready_to_mine: false };
      // Persist before opening the miner. Even a failed consent/funds check cannot
      // switch a later call to another epoch and abandon an existing journey.
      if (supplied.admitEpoch && !await supplied.admitEpoch(epoch.account.data.startTime))
        return { phase: "bootstrap", bootstrap: { state: "cadence-wait", nextAction: "retry-later",
          ready_to_mine: false, minimumContextSlot: fence.toString() }, ready_to_mine: false };
      state.selected = { ...selected, seed, startTime: String(epoch.account.data.startTime) };
      await store.save(state);
    }
    await supplied.onEpochSelected?.(epoch.account.data.startTime, selected.epoch, selected.number);
    const client = await NativeMiningClient.open({ ...copied, directory: join(copied.directory, "mining"),
      epoch: selected.epoch }, fence);
    return { phase: "mining", epoch: selected.epoch, epochNumber: selected.number, value: await use(client) };
  } finally {
    await release();
  }
}

export class NativeMiningClient {
  readonly program: Program<Solana>;
  readonly store: CheckpointFile<JourneyCheckpoint>;
  private checkpoint?: JourneyCheckpoint;
  private genesis?: string;
  private lease?: JourneyLease;
  private readonly paidTip?: NativePaidTipPlanV1;
  private readonly cleanupMode: NativeClientOptions["cleanupMode"];
  readonly #aggregatePlan?: NativeAggregatePlanV1;
  private precomputeConsent?: Uint8Array;
  private preworkReceipt?:Address;
  private admittedEpochHash?: string;
  #view?: NativeSnapshotV1;
  #admittedInTick = false;
  /** The journey's epoch number, and whether its epoch account was closed (epochClosedV1). */
  #epochNumber = 0n;
  #epochClosed = false;
  readonly #miningBudget?: Readonly<NativeMiningBudgetV1>;
  private constructor(readonly options: NativeClientOptions, private readonly initialReadFence: bigint = 0n) {
    this.program = new Program<Solana>(idl, { rpc: options.rpc });
    this.cleanupMode = options.cleanupMode;
    this.#miningBudget = options.miningBudget;
    this.#aggregatePlan = options.aggregate ? copyNativeAggregatePlanV1(options.aggregate) : undefined;
    this.paidTip=options.paidTip?Object.freeze({...options.paidTip,
      ...(options.paidTip.pdaAuthorization?{pdaAuthorization:Object.freeze({...options.paidTip.pdaAuthorization})}:{}),
      ...(options.paidTip.detachedConsent?{detachedConsent:Uint8Array.from(options.paidTip.detachedConsent)}:{})}):undefined;
    this.store = options.aggregate ? new CheckpointFile(options.directory, {
      filename:"aggregate-v1.json",
      initial:binding=>({version:1,binding,kind:"native-aggregate-v1",completedActions:[]}),
      decode:(text,binding)=>{
        const parsed:unknown=JSON.parse(text);
        if(typeof parsed!=="object" || parsed===null || !("kind" in parsed) || parsed.kind!=="native-aggregate-v1")
          throw new Error("Aggregate checkpoint kind differs; no legacy relabeling");
        return decodeCheckpoint(text,binding);
      },
    }) : options.paidTip ? new CheckpointFile(options.directory, {
      filename:options.paidTip.pdaAuthorization?"pda-paid-tip-v1.json":"paid-tip-v1.json",
      initial:binding=>({version:1,binding,kind:options.paidTip?.pdaAuthorization?"native-pda-paid-tip-v1":"native-paid-tip-v1",recipientConsent:hex(this.precomputeConsent??new Uint8Array()),...(this.preworkReceipt?{pdaReceipt:this.preworkReceipt}:{}),completedActions:[]}),
      decode:(text,binding)=>{
        const parsed:unknown=JSON.parse(text);
        if(typeof parsed!=="object" || parsed===null || !("kind" in parsed) || parsed.kind!==(options.paidTip?.pdaAuthorization?"native-pda-paid-tip-v1":"native-paid-tip-v1"))
          throw new Error("Paid-tip checkpoint kind differs; no legacy relabeling");
        const decoded=decodeCheckpoint(text,binding);
        if(options.paidTip?.pdaAuthorization && (!("pdaReceipt" in parsed) || parsed.pdaReceipt!==this.preworkReceipt))
          throw new Error("PDA receipt checkpoint binding differs; no relabeling");
        if(!("recipientConsent" in parsed) || parsed.recipientConsent!==hex(this.precomputeConsent??new Uint8Array()))
          throw new Error("Paid-tip checkpoint authorization binding differs; no legacy relabeling");
        return decoded;
      },
    }) : new CheckpointStore(options.directory);
  }
  /** `closedEpoch`: the selection's record of the journey's epoch (its number and seed), so a
   * journey whose epoch account was closed can still be opened to finish. */
  static async open(options: NativeClientOptions, minimumContextSlot: bigint = 0n,
    closedEpoch?: { number: bigint; seed: Uint8Array }): Promise<NativeMiningClient> {
    if (typeof minimumContextSlot !== "bigint" || minimumContextSlot < 0n || minimumContextSlot > (1n << 64n) - 1n)
      throw new Error("Initial mining read fence must be native u64");
    options = admittedOptions(immutableMiningBudgetOptions(options));
    if (options.cleanupMode !== undefined && options.cleanupMode !== "independent"
      && options.cleanupMode !== "atomic-direct-v1")
      throw new Error("Unknown native cleanup mode");
    if (options.cleanupMode === "atomic-direct-v1" && (options.paidTip || options.aggregate))
      throw new Error("Atomic direct cleanup supports only direct zero-tip journeys");
    if (options.recipient === SYSTEM)
      throw new Error("Native reward recipient must be nonzero");
    if (
      options.boundaryRpcs[0].identity === options.boundaryRpcs[1].identity ||
      options.boundaryRpcs[0].rpc === options.boundaryRpcs[1].rpc
    )
      throw new Error(
        "Distinct boundary provider identities and transports required",
      );
    if(options.paidTip) {
      const plan=options.paidTip;
      if(typeof plan.amount!=="bigint" || plan.amount<=0n || plan.amount>(1n<<64n)-1n)
        throw new Error("Paid tip must be positive native u64 units");
      if(plan.pdaAuthorization && (!isOffCurveAddress(options.recipient) || plan.detachedConsent))
        throw new Error("PDA worker requires off-curve runtime authorization, not a key signature");
      if(options.recipient!==options.signer.address && !plan.detachedConsent && !plan.pdaAuthorization)
        throw new Error("Paid client requires actual recipient self-signing or detached consent; PDA adapter recovery remains separate");
      if(plan.detachedConsent && plan.detachedConsent.length!==64)
        throw new Error("Detached recipient consent must be an actual64-byte signature");
      if(plan.payee!==null)address(plan.payee);
      options=Object.freeze({...options,paidTip:Object.freeze({...plan,
        ...(plan.pdaAuthorization?{pdaAuthorization:Object.freeze({...plan.pdaAuthorization})}:{}),
        ...(plan.detachedConsent?{detachedConsent:Uint8Array.from(plan.detachedConsent)}:{})})});
    }
    if(options.aggregate) {
      if(options.paidTip?.pdaAuthorization && !options.paidTip.pdaAuthorization.rootAdmissionInstruction)
        throw new Error("PDA aggregate requires actual root admission controller before work");
      options=Object.freeze({...options,aggregate:copyNativeAggregatePlanV1(options.aggregate)});
    }
    const deployment = options.deployment;
    // A due admission reads the epoch across every endpoint; otherwise one snapshot does.
    const closable = closedEpoch ? { epochNumber: closedEpoch.number } : {};
    const admitted = !deployment ? undefined : deployment.admissionDue
      ? await deployment.admit(minimumContextSlot, { epoch: options.epoch, ...closable })
      : await deployment.snapshot(minimumContextSlot, { epoch: options.epoch, ...closable, clock: false });
    // Without a deployment, only a journey that knows its epoch reads whether it was closed.
    const legacyClosed = !deployment && closedEpoch ? await readNativeSnapshotV1(options.rpc, options.currency,
      minimumContextSlot, { commitment: minimumContextSlot > 0n ? "finalized" : "confirmed", epoch: options.epoch,
        epochNumber: closedEpoch.number, clock: false }) : undefined;
    const closed = admitted?.epochClosed ?? legacyClosed?.epochClosed;
    if (admitted) minimumContextSlot = admitted.slot;
    const client = new NativeMiningClient(options, minimumContextSlot);
    let config: Currency;
    /** The epoch's identity: from its account, or for a closed epoch from the selection. */
    let epoch: Pick<Epoch, "currency" | "number" | "seed">;
    if (closed) {
      const canonicalEpoch = await client.pda("native-epoch", addrBytes(options.currency),
        new Uint8Array(getU64Encoder().encode(closedEpoch!.number)));
      if (options.epoch !== canonicalEpoch) throw new Error("Closed epoch is not its canonical currency/number PDA");
      config = (admitted ?? legacyClosed)!.currency;
      epoch = { currency: options.currency, number: closedEpoch!.number, seed: Array.from(closedEpoch!.seed) };
      client.#epochClosed = true;
    } else if (admitted) {
      if (!admitted.epoch) throw new Error("Admitted mining epoch is missing");
      config = admitted.currency; epoch = admitted.epoch;
      const canonicalEpoch = await client.pda("native-epoch", addrBytes(options.currency), new Uint8Array(getU64Encoder().encode(epoch.number)));
      if (epoch.currency !== options.currency || epoch.number === 0n || options.epoch !== canonicalEpoch
        || !new Uint8Array(epoch.seed).some(Boolean))
        throw new Error("Deployment admission selected epoch domain/seed differs");
      client.admittedEpochHash = immutableEpochHashV1(admitted.epoch);
    } else if (minimumContextSlot > 0n) {
      const currencyRead = await client.program.account.nativeCurrency.fetchAndContext(options.currency,
        { commitment: "finalized", minContextSlot: minimumContextSlot });
      if (currencyRead.context.slot < minimumContextSlot) throw new Error("Initial currency reader did not meet handed-off fence");
      const epochRead = await client.program.account.nativeEpoch.fetchAndContext(options.epoch,
        { commitment: "finalized", minContextSlot: currencyRead.context.slot });
      if (epochRead.context.slot < currencyRead.context.slot) throw new Error("Initial epoch reader did not meet handed-off fence");
      config = currencyRead.account.data; epoch = epochRead.account.data;
    } else {
      config = await client.currency(); epoch = await client.epoch();
    }
    if (epoch.currency !== options.currency)
      throw new Error("Epoch belongs to another currency");
    client.#epochNumber = epoch.number;
    // An admitted deployment has read these endpoints' genesis.
    const genesis = deployment ? deployment.pins.genesis : await options.rpc.getGenesisHash().send();
    if (
      hex(new Uint8Array(getBase58Encoder().encode(genesis))) !==
      hex(new Uint8Array(config.genesis))
    )
      throw new Error(
        "Actual RPC genesis differs from immutable currency domain",
      );
    if(client.paidTip && !client.paidTip.pdaAuthorization) {
      const plan=client.paidTip;
      if(plan.amount>config.epochBudget)throw new Error("Tip exceeds immutable deployment maximum");
      const digest=nativeTipAuthorizationHashV1({genesis:new Uint8Array(config.genesis),miningProgram:PROGRAM,
        currency:options.currency,epoch:options.epoch,number:epoch.number,recipient:options.recipient},plan.amount,plan.payee);
      let signature:Uint8Array|undefined=plan.detachedConsent;
      if(!signature) {
        if(options.signer.address!==options.recipient || !isMessagePartialSigner(options.signer))
          throw new Error("Positive native work requires recipient exact-terms message authorization before computation");
        try {
          const signed=await options.signer.signMessages([createSignableMessage(Uint8Array.from(digest))]);
          signature=signed[0]?.[options.recipient];
        }catch(error){
          throw error instanceof Error?error:new Error(`Recipient consent signing failed: ${String(error)}`);
        }
      }
      if(!signature)throw new Error("Recipient consent signature is missing");
      // Wallet-owned buffers never become verification inputs or stored state.
      const verifiedSignature=Uint8Array.from(signature);
      assertIsSignatureBytes(verifiedSignature);
      if(!await verifySignature(await getPublicKeyFromAddress(options.recipient),verifiedSignature,digest))
        throw new Error("Invalid recipient consent for exact native domain and terms");
      client.precomputeConsent=verifiedSignature;
    }
    const immutable = immutableCurrencyConfigurationV1(config);
    client.genesis = genesis;
    if(client.paidTip?.pdaAuthorization)client.preworkReceipt=await deriveNativePdaWorkConsentV1(PROGRAM,options.currency,options.epoch,options.recipient);
    const binding = createHash("sha256")
      .update(
        JSON.stringify(
          {
            program: PROGRAM,
            currency: options.currency,
            epoch: options.epoch,
            recipient: options.recipient,
            payer: options.signer.address,
            ...(client.#miningBudget ? { miningBudgetV1: client.#miningBudget } : {}),
            ...(options.deploymentAdmission ? { deploymentAdmission: options.deploymentAdmission } : {}),
            ...(client.#aggregatePlan?{aggregate:nativeAggregateBindingV1(client.#aggregatePlan)}:{}),
            genesis,
            ...(client.preworkReceipt?{pdaReceipt:client.preworkReceipt}:{}),
            configuration: immutable,
            epochSeed: epoch.seed,
            epochNumber: epoch.number,
            ...(client.precomputeConsent?{precomputeAuthorization:hex(client.precomputeConsent)}:{}),
            ...(options.paidTip?{paidTip:{kind:options.paidTip.pdaAuthorization?"native-pda-paid-tip-v1":"native-paid-tip-v1",controller:options.paidTip.pdaAuthorization?.controller,amount:options.paidTip.amount,
              payee:options.paidTip.payee,detachedConsent:options.paidTip.detachedConsent?hex(options.paidTip.detachedConsent):null}}:{}),
          },
          (_, value: unknown) =>
            typeof value === "bigint" ? value.toString() : value,
        ),
      )
      .digest("hex");
    // Only immutable fields enter the binding. Operational counters must not
    // invalidate a restart after another miner admitted or collected a claim.
    client.checkpoint = await client.store.load(binding);
    return client;
  }
  private aggregate() {
    const plan=this.#aggregatePlan;
    if(!plan || !this.state().commitment)throw new Error("Missing aggregate commitment plan");
    return prepareNativeAggregateV1(plan,raw(this.state().commitment!));
  }
  private async aggregatePath(config:Currency,epoch:Pick<Epoch,"number">,verification:Address) {
    const plan=this.#aggregatePlan, state=this.state();
    if(!plan || !state.transcript)throw new Error("Missing aggregate transcript");
    const prepared=this.aggregate();
    const root=await deriveNativeRootV1(PROGRAM,this.options.epoch,prepared.value);
    const domain={genesis:new Uint8Array(config.genesis),miningProgram:PROGRAM,currency:this.options.currency,
      epoch:this.options.epoch,number:epoch.number,recipient:this.options.recipient};
    const binding=nativeRootPathBindingV1(domain,verification,raw(state.transcript),root,prepared.value,
      this.options.signer.address,plan.position,prepared.siblings,this.paidTip?.amount??0n,this.paidTip?.payee??null);
    return {...prepared,...binding,root,domain,membership:await deriveNativeRootPathV1(PROGRAM,verification,this.options.signer.address,binding.binding)};
  }
  private async requirePdaWorkConsent(config:Currency,epoch:Epoch):Promise<void> {
    const plan=this.paidTip;
    if(!plan?.pdaAuthorization)throw new Error("Missing PDA authorization mode");
    const receipt=await deriveNativePdaWorkConsentV1(PROGRAM,this.options.currency,this.options.epoch,this.options.recipient);
    const previous=BigInt(this.state().minimumContextSlot??"0");
    const read=await this.program.account.nativePdaWorkConsent.fetchNullableAndContext(receipt,{commitment:"finalized",minContextSlot:previous});
    if(!read.account.exists)throw new Error("Finalized PDA pre-work consent is absent");
    let fence=read.context.slot>previous?read.context.slot:previous;
    const epochRead=await this.program.account.nativeEpoch.fetchAndContext(this.options.epoch,{commitment:"finalized",minContextSlot:fence});
    if(epochRead.context.slot>fence)fence=epochRead.context.slot;
    const configRead=await this.program.account.nativeCurrency.fetchAndContext(this.options.currency,{commitment:"finalized",minContextSlot:fence});
    if(configRead.context.slot>fence)fence=configRead.context.slot;
    const stored=read.account.data,finalEpoch=epochRead.account.data,finalConfig=configRead.account.data;
    const digest=nativeTipAuthorizationHashV1({genesis:new Uint8Array(finalConfig.genesis),miningProgram:PROGRAM,
      currency:this.options.currency,epoch:this.options.epoch,number:finalEpoch.number,recipient:this.options.recipient},plan.amount,plan.payee);
    if(stored.currency!==this.options.currency || stored.epoch!==this.options.epoch || stored.recipient!==this.options.recipient
      || stored.controller!==plan.pdaAuthorization.controller || stored.rentRecipient!==this.options.signer.address
      || stored.number!==finalEpoch.number || stored.proofDeadline!==finalEpoch.proofDeadline
      || hex(new Uint8Array(stored.seed))!==hex(new Uint8Array(finalEpoch.seed))
      || hex(new Uint8Array(stored.authorization))!==hex(digest)
      || stored.createdTime>=finalEpoch.commitDeadline || stored.createdSlot>read.context.slot
      || plan.amount>finalConfig.epochBudget || finalEpoch.currency!==this.options.currency
      || hex(new Uint8Array(finalEpoch.seed))!==hex(new Uint8Array(epoch.seed))
      || hex(new Uint8Array(finalConfig.genesis))!==hex(new Uint8Array(config.genesis)))
      throw new Error("Finalized PDA pre-work consent domain/terms differ");
    this.state().minimumContextSlot=fence.toString();
    await this.store.save(this.state());
  }
  private async submitPdaRootAdmission(config:Currency,_epoch:Epoch,accounts:NativePdaRootTipAccountsV1):Promise<ClientState> {
    return this.submitPdaAdmission(config,{...accounts,commitment:accounts.membership},accounts);
  }
  private async submitPdaAdmission(config:Currency,accounts:import("./pda-tip-v1.js").NativePdaTipAccountsV1,rootAccounts?:NativePdaRootTipAccountsV1):Promise<ClientState> {
    const plan=this.paidTip;
    if(!plan?.pdaAuthorization)throw new Error("Missing actual PDA controller");
    const adapter=rootAccounts?plan.pdaAuthorization.rootAdmissionInstruction:undefined;
    if(rootAccounts && !adapter)throw new Error("PDA aggregate requires its actual root admission controller adapter");
    const controller=rootAccounts?adapter!(rootAccounts,plan.amount,plan.payee):plan.pdaAuthorization.admissionInstruction(accounts,plan.amount,plan.payee);
    if(controller.programAddress!==plan.pdaAuthorization.controller)throw new Error("PDA controller differs from immutable plan");
    const epoch=await this.epoch();
    const domain={genesis:new Uint8Array(config.genesis),miningProgram:PROGRAM,
      currency:this.options.currency,epoch:this.options.epoch,number:epoch.number,recipient:this.options.recipient};
    // Standalone advancement is independently valid: when the check finds the latest epoch over,
    // the advance is sent alone and finalized before the controller's exact future-admission
    // account bindings are rebuilt.
    return this.submitPrefixed("admit",async()=>config,(check,latest)=>rootAccounts
      ?buildNativePdaRootTipHandoffV1(this.program,domain,plan.amount,plan.payee,config.epochBudget,rootAccounts,controller,check,latest)
      :buildNativePdaTipHandoffV1(this.program,domain,plan.amount,plan.payee,config.epochBudget,accounts,controller,check,latest),
    "pda-admit-advance");
  }
  /** This tick's snapshot while it still meets the journal's fence (an admission, a balance
   * read or native work may have raised it since). */
  private currentView(): NativeSnapshotV1 | undefined {
    return this.#view && this.#view.slot >= this.readOptions().minContextSlot ? this.#view : undefined;
  }
  private async currency(): Promise<Currency> {
    const view = this.currentView();
    if (view) return view.currency;
    const currency = (await this.program.account.nativeCurrency.fetch(this.options.currency, this.readOptions())).data;
    if (this.options.deploymentAdmission && nativeDeploymentCurrencyHashV1(currency)
      !== this.options.deploymentAdmission.immutableCurrencySha256)
      throw new Error("Deployment admission subsequent currency configuration differs");
    return currency;
  }
  private async epoch(): Promise<Epoch> {
    const view = this.currentView();
    if (view?.epoch) return view.epoch;
    const epoch = (await this.program.account.nativeEpoch.fetch(this.options.epoch, this.readOptions())).data;
    if (this.admittedEpochHash && immutableEpochHashV1(epoch) !== this.admittedEpochHash)
      throw new Error("Deployment admission subsequent epoch configuration differs");
    return epoch;
  }
  private state(): JourneyCheckpoint {
    if (!this.checkpoint) throw new Error("Client not initialized");
    return this.checkpoint;
  }
  private readOptions(commitment: "confirmed" | "finalized" = "confirmed") {
    return {
      commitment,
      minContextSlot: BigInt(this.checkpoint?.minimumContextSlot ?? "0") > this.initialReadFence
        ? BigInt(this.checkpoint?.minimumContextSlot ?? "0") : this.initialReadFence,
    };
  }
  private async pda(
    label: string,
    ...seeds: Array<Uint8Array>
  ): Promise<Address> {
    return (
      await getProgramDerivedAddress({
        programAddress: PROGRAM,
        seeds: [utf8(label), ...seeds],
      })
    )[0];
  }
  private statement(config: Currency, epoch: Epoch): MiningStatement {
    return {
      genesis: new Uint8Array(config.genesis),
      program: PROGRAM,
      currency: this.options.currency,
      recipient: this.options.recipient,
      modulus: new Uint8Array(config.modulus),
      squarings: config.squarings,
      epoch: epoch.number,
      seed: new Uint8Array(epoch.seed),
      ...(this.paidTip?{paidTip:{...this.paidTip,budget:config.epochBudget}}:{}),
    };
  }
  /** Potential fixed-program allocations, not a claim of rent actually charged.
   * Existing accounts/refunds are deliberately not credited before execution. */
  private async miningRent(action: string, advance: boolean): Promise<bigint> {
    const sizes: Array<number> = [];
    if (advance) sizes.push(this.program.account.nativeEpoch.size);
    if (action === "commit") sizes.push(this.#aggregatePlan
      ? this.program.account.nativeRoot.size : this.program.account.nativeCommitment.size);
    else if (action === "begin") sizes.push(this.program.account.nativeVerification.size);
    else if (action === "root-path-begin") sizes.push(this.program.account.nativeRootPath.size);
    else if (action === "admit") {
      sizes.push(this.program.account.nativeClaim.size);
      if (this.paidTip) sizes.push(this.program.account.nativeTip.size);
    } else if (action === "collect") {
      const config = await this.currency(), floor = BigInt(this.state().minimumContextSlot ?? "0");
      const mint = await this.options.rpc.getAccountInfo(config.mint,
        { encoding: "base64", commitment: "finalized", minContextSlot: floor }).send();
      if (mint.context.slot < floor || !mint.value || mint.value.executable
        || mint.value.space !== BigInt(getMintSize()) || mint.value.data[1] !== "base64"
        || getBase64Encoder().encode(mint.value.data[0]).length !== getMintSize())
        throw new Error("Budgeted collection requires a finalized fixed-layout Gate mint");
      const classic = address("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
      const extensions = address("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
      if (mint.value.owner !== classic && mint.value.owner !== extensions)
        throw new Error("Budgeted collection token program is unsupported");
      // Pinned ATA8 requests ImmutableOwner. For a base-layout extensions mint:
      // base token bytes + AccountType byte + u16 type/u16 length + empty payload.
      const size = getTokenSize() + (mint.value.owner === extensions ? 1 + 2 + 2 : 0);
      sizes.push(size);
      if (this.paidTip && (this.paidTip.payee ?? this.options.signer.address) !== this.options.recipient)
        sizes.push(size);
      this.state().minimumContextSlot = mint.context.slot.toString();
    } else if (!/^(upload|advance|root-path):(0|[1-9][0-9]*)$/.test(action)
      && !["close-direct-v1", ...Object.values(CLOSE_ACTIONS)].includes(action))
      throw new Error("Mining allocation budget is unavailable for this action");
    let total = 0n;
    for (const size of sizes) {
      if (!Number.isSafeInteger(size) || size <= 0) throw new Error("Native allocation size is unavailable");
      const rent = await this.options.rpc.getMinimumBalanceForRentExemption(BigInt(size),
        { commitment: "finalized" }).send();
      if (typeof rent !== "bigint" || rent < 0n || rent > (1n << 64n) - 1n)
        throw new Error("Native allocation rent quote is unavailable");
      total += rent;
      if (total > (1n << 64n) - 1n) throw new Error("Native allocation rent exceeds u64");
    }
    if (this.#miningBudget && total > this.#miningBudget.maximumRentLamports)
      throw new Error("Native allocation rent exceeds mining budget");
    return total;
  }
  private async miningTransactions(action: string, advance = false): Promise<DurableTransactions> {
    let budget: NativeSubmissionBudget | undefined;
    if (this.#miningBudget) {
      if (this.paidTip?.pdaAuthorization) throw new Error("Budgeted PDA controller debit is unbounded");
      const state = this.state();
      if (state.pending) {
        const saved: unknown = Reflect.get(state, "miningReservationV1");
        if (typeof saved !== "object" || saved === null || Array.isArray(saved)
          || Object.keys(saved).sort().join(" ") !== "action advance version"
          || !("version" in saved) || saved.version !== 1
          || !("action" in saved) || saved.action !== state.pending.action || saved.action !== action
          || !("advance" in saved) || typeof saved.advance !== "boolean")
          throw new Error("Pending native mining budget reservation differs");
        advance = saved.advance;
      }
      const rent = await this.miningRent(action, advance);
      budget = { maximumFeeLamports: this.#miningBudget.maximumFeeLamports,
        additionalDebitLamports: rent, reserveLamports: this.#miningBudget.reserveLamports };
      // The unchanged helper saves this descriptor atomically WITH its pending
      // signed wire. Unsigned refusal never makes it a durable new submission.
      if (!state.pending) Reflect.set(state, "miningReservationV1", { version: 1, action, advance });
    }
    return new DurableTransactions(this.options.rpc, this.options.signer, this.store,
      this.state(), this.options.maximumPriorityMicroLamports, budget, () => this.admitForAction());
  }
  /** Admits the deployment (with this journey's epoch) unless that already happened in this
   * tick: every signature and every native computation follows an admission in its tick. */
  private async admitForAction(): Promise<void> {
    const deployment = this.options.deployment;
    if (!deployment || this.#admittedInTick) return;
    const admitted = await deployment.admit(this.readOptions("finalized").minContextSlot,
      { epoch: this.options.epoch, epochNumber: this.#epochNumber });
    if (admitted.epochClosed) this.#epochClosed = true;
    else if (!admitted.epoch || immutableEpochHashV1(admitted.epoch) !== this.admittedEpochHash)
      throw new Error("Deployment admission opened immutable epoch anchor differs");
    this.#admittedInTick = true;
    this.state().minimumContextSlot = admitted.slot.toString();
    await this.store.save(this.state());
  }
  /** This tick's fenced snapshot: currency, epoch, Clock and `accounts` from one read. */
  private async observe(accounts: ReadonlyArray<Address>): Promise<NativeSnapshotV1> {
    const request: NativeSnapshotRequestV1 = { commitment: "confirmed", epoch: this.options.epoch, accounts,
      epochNumber: this.#epochNumber, ...(this.admittedEpochHash ? { epochAnchor: this.admittedEpochHash } : {}) };
    const fence = this.readOptions().minContextSlot;
    this.#view = this.options.deployment ? await this.options.deployment.snapshot(fence, request)
      : await readNativeSnapshotV1(this.options.rpc, this.options.currency, fence, request);
    return this.#view;
  }
  private async admitWorkBudget(action: "commit" | "begin"): Promise<void> {
    const budget = this.#miningBudget;
    if (!budget) return;
    if (this.paidTip?.pdaAuthorization) throw new Error("Budgeted PDA controller debit is unbounded; no work");
    // The commitment/proof bytes do not exist before C work. Reserve the caller's
    // maximum permitted fee, not an invented exact-message quote, for this step.
    const rent = await this.miningRent(action, true);
    const needed = budget.maximumFeeLamports + rent + budget.reserveLamports;
    if (needed > (1n << 64n) - 1n) throw new Error("Mining fee/rent/reserve exceeds u64");
    const floor = BigInt(this.state().minimumContextSlot ?? "0");
    const balance = await this.options.rpc.getBalance(this.options.signer.address,
      { commitment: "finalized", minContextSlot: floor }).send();
    if (balance.context.slot < floor || typeof balance.value !== "bigint" || balance.value > (1n << 64n) - 1n)
      throw new Error("Payer balance is unavailable before work");
    if (balance.value < needed)
      throw new NativeBudgetRefusal("insufficient_funds", "Payer cannot cover mining fee/rent/reserve before work");
    this.state().minimumContextSlot = balance.context.slot.toString();
    await this.store.save(this.state());
  }
  private async submit(
    action: string,
    instruction: Instruction,
    beforePrefix: readonly Instruction[] = [],
  ): Promise<ClientState> {
    return this.submitPrefixed(action, () => this.currency(), (prefix) => [...beforePrefix, prefix, instruction]);
  }
  /** The epoch prefix of a mining transaction for `config`'s latest epoch: its address,
   * check_epoch_advance, and the advance_epoch that replaces the check once that epoch is over. */
  private async epochPrefix(config: Currency) {
    const epochAddress = (number: bigint) => this.pda("native-epoch", addrBytes(this.options.currency),
      new Uint8Array(getU64Encoder().encode(number)));
    const latest = config.latestEpoch === 0n ? PROGRAM : await epochAddress(config.latestEpoch);
    const check = this.program.instruction.checkEpochAdvance({ accounts: {
      currency: this.options.currency, slotHashes: SLOT_HASHES, latestEpoch: latest } });
    const advance = async () => this.program.instruction.advanceEpoch({ accounts: {
      payer: this.options.signer.address, currency: this.options.currency, slotHashes: SLOT_HASHES,
      latestEpoch: latest, nextEpoch: await epochAddress(config.latestEpoch + 1n),
      lastSeededEpoch: config.lastSeededEpoch === 0n || config.lastSeededEpoch === config.latestEpoch
        ? PROGRAM : await epochAddress(config.lastSeededEpoch),
      miningProgram: PROGRAM, systemProgram: SYSTEM } });
    return { latest, check, advance };
  }
  /** Submits the instructions `build` makes around an epoch prefix. When the check refuses in
   * simulation because the latest epoch is over (reaction `advance`), the same instructions are
   * built again around advance_epoch, or, with `advanceAlone`, the advance is sent by itself
   * under that action and the caller rebuilds on a later tick. Any other refusal stands. */
  private async submitPrefixed(action: string, currency: () => Promise<Currency>,
    build: (prefix: Instruction, latest: Address) => ReadonlyArray<Instruction>, advanceAlone?: string): Promise<ClientState> {
    // The budget reservation (which may raise the read fence) comes before the currency read.
    const tx = await this.miningTransactions(action);
    const prefix = await this.epochPrefix(await currency());
    // A verifier step runs at the program's per-step compute envelope (its prefix included).
    const budget = /^advance:(0|[1-9][0-9]*)$/.test(action) ? { computeUnitLimit: NATIVE_PROOF_STEP_COMPUTE_UNITS } : {};
    let result;
    try {
      result = await tx.submitInstructions(action, build(prefix.check, prefix.latest), budget);
    } catch (thrownObject) {
      // In JS it is possible to throw anything. Preserve actual Errors and
      // normalize programmer/RPC mistakes before exposing this API refusal.
      const error = thrownObject instanceof Error ? thrownObject : new Error(`Non-Error thrown: ${String(thrownObject)}`);
      if (!(error instanceof SimulationRefused) || error.reaction !== "advance") throw error;
      const advance = await prefix.advance();
      if (advanceAlone) result = await tx.submitInstructions(advanceAlone, [advance]);
      else {
        const fallback = this.#miningBudget ? await this.miningTransactions(action, true) : tx;
        result = await fallback.submitInstructions(action, build(advance, prefix.latest), budget);
      }
    }
    return result === "finalized" ? "submitted" : "pending";
  }
  private async submitDirectCleanup(
    verification: Address,
    claim: Address,
    epoch: Epoch,
  ): Promise<ClientState | null> {
    const state = this.state();
    if (!state.commitment || !state.transcript) throw new Error("Missing direct cleanup transcript");
    let fence = BigInt(state.minimumContextSlot ?? "0");
    const progressRead = await this.program.account.nativeVerification.fetchNullableAndContext(
      verification, { commitment: "finalized", minContextSlot: fence },
    );
    if (progressRead.context.slot > fence) fence = progressRead.context.slot;
    const claimRead = await this.program.account.nativeClaim.fetchNullableAndContext(
      claim, { commitment: "finalized", minContextSlot: fence },
    );
    if (claimRead.context.slot > fence) fence = claimRead.context.slot;
    const commitment = await this.pda("native-commit", addrBytes(this.options.epoch), raw(state.commitment));
    const commitmentRead = await this.program.account.nativeCommitment.fetchNullableAndContext(
      commitment, { commitment: "finalized", minContextSlot: fence },
    );
    if (commitmentRead.context.slot > fence) fence = commitmentRead.context.slot;
    // A partially cleaned journey resumes through the unchanged independent route.
    if (!progressRead.account.exists || !claimRead.account.exists || !commitmentRead.account.exists) return null;
    const progress = progressRead.account.data;
    const collected = claimRead.account.data;
    const registered = commitmentRead.account.data;
    if (progress.currency !== this.options.currency || progress.epoch !== this.options.epoch
      || progress.recipient !== this.options.recipient || progress.core.authority !== this.options.signer.address
      || progress.rentRecipient !== this.options.signer.address
      || progress.core.verified !== 1n || progress.number !== epoch.number || progress.expires !== epoch.proofDeadline
      || hex(new Uint8Array(progress.seed)) !== hex(new Uint8Array(epoch.seed))
      || hex(new Uint8Array(progress.core.transcript)) !== hex(raw(state.transcript))
      || collected.currency !== this.options.currency || collected.epoch !== this.options.epoch
      || collected.recipient !== this.options.recipient || collected.admitted !== 1n || collected.collected !== 1n
      || collected.expires !== epoch.proofDeadline
      || registered.currency !== this.options.currency || registered.epoch !== this.options.epoch
      || registered.registered !== 1n || registered.expires !== epoch.proofDeadline
      || hex(new Uint8Array(registered.value)) !== hex(raw(state.commitment)))
      throw new Error("Finalized direct cleanup domain or eligibility differs");
    const clock = await fetchSysvarClock(this.options.rpc, { commitment: "finalized", minContextSlot: fence });
    // The ladder decides: all three closes must be allowed now, and it gives their order.
    const all = new Set<NativeCleanupAccountV1>(["proof", "claim", "commitment"]);
    const closable = nextCloseV1("direct", all, clock.unixTimestamp, epoch.proofDeadline, "collected").closable;
    if (closable.length !== all.size) return null;
    if (clock.slot > fence) fence = clock.slot;
    state.minimumContextSlot = fence.toString();
    await this.store.save(state);
    const config = await this.currency();
    const { check } = await this.epochPrefix(config);
    const held: Record<string, HeldAccount> = {
      proof: { address: verification, data: progress }, claim: { address: claim, data: collected },
      commitment: { address: commitment, data: registered } };
    const transactions = await this.miningTransactions("close-direct-v1");
    try {
      // Each original top-level handler retains its own adjacent same-currency check.
      const result = await transactions.submitInstructions("close-direct-v1",
        closable.flatMap((account) => [check, this.closeInstruction(account, held[account]!)]));
      return result === "finalized" ? "submitted" : "pending";
    } catch (thrownObject) {
      // Only an unsigned simulation refusal can select the old route. Once a
      // wire is signed/journaled, normal pending reconciliation owns its lifetime.
      if (thrownObject instanceof SimulationRefused && !state.pending) return null;
      throw thrownObject instanceof Error ? thrownObject : new Error(`Non-Error thrown: ${String(thrownObject)}`);
    }
  }
  private async finalizedBoundaries(
    epoch: Epoch,
  ): Promise<Array<FinalizedBoundary> | null> {
    const reports: Array<FinalizedBoundary> = [];
    // Both observations query one identical finalized slot; a single configured
    // transport must not be disguised as two independent providers by callers.
    const slots = await Promise.all(
      this.options.boundaryRpcs.map((r) =>
        r.rpc.getSlot(this.readOptions("finalized")).send(),
      ),
    );
    const observedSlot = slots[0] < slots[1] ? slots[0] : slots[1];
    const fence = BigInt(this.state().minimumContextSlot ?? "0");
    const slot = observedSlot > fence ? observedSlot : fence;
    for (const provider of this.options.boundaryRpcs) {
      const rpc = provider.rpc;
      if ((await rpc.getGenesisHash().send()) !== this.genesis)
        throw new Error("Boundary provider belongs to another genesis");
      const clock = await fetchSysvarClock(rpc, {
        commitment: "finalized",
        minContextSlot: slot,
      });
      if (clock.unixTimestamp < epoch.commitDeadline) return null;
      const block = await rpc
        .getBlock(slot, {
          commitment: "finalized",
          transactionDetails: "none",
          rewards: false,
          maxSupportedTransactionVersion: 0,
        })
        .send();
      if (
        !block ||
        block.blockTime === null ||
        block.blockTime < epoch.commitDeadline
      )
        return null;
      reports.push({
        slot,
        hash: `0x${hex(new Uint8Array(getBase58Encoder().encode(block.blockhash)))}`,
        timestamp: block.blockTime,
        finalizedSlot: slot,
      });
    }
    if (
      reports[0].hash !== reports[1].hash ||
      reports[0].timestamp !== reports[1].timestamp
    )
      throw new Error("Finalized boundary providers disagree");
    return reports;
  }
  async tick(): Promise<ClientState> {
    const release = await this.store.lock();
    this.lease = release;
    this.#admittedInTick = false;
    try {
      return await this.tickLocked();
    } finally {
      this.#view = undefined;
      delete this.lease;
      await release();
    }
  }
  /** Anyone closed this journey's epoch (its proof window is over and every admitted claim was
   * collected): the journey reconciles what it sent without sending again, then closes what
   * it holds and ends `closed` (its claim collected) or `expired` (no claim). */
  private async finishClosedEpoch(view: NativeSnapshotV1, claim: Address): Promise<ClientState> {
    const state = this.state();
    if (state.pending) {
      await (await this.miningTransactions(state.pending.action)).reconcile(false);
      return state.pending ? "pending" : "submitted";
    }
    const clock = view.clock!;
    // The closed epoch's own deadlines are gone; the held accounts carry the proof deadline.
    const epoch = { number: this.#epochNumber };
    const claimed = decodeMiningAccountV1<IdlAccounts<Solana>["nativeClaim"]>("nativeClaim", view.accounts.get(claim));
    if (claimed && claimed.collected !== 1n)
      throw new Error("A closed native epoch holds this journey's uncollected claim: inconsistent chain state");
    if (claimed || state.collected) {
      if (!state.collected) {
        const settled = await this.program.account.nativeClaim.fetchNullableAndContext(claim, this.readOptions("finalized"));
        if (!settled.account.exists || settled.account.data.collected !== 1n) return "pending";
        state.collected = true;
        await this.store.save(state);
      }
      if (!this.options.recoverRent) return "collected";
      return this.cleanUp("collected", view.currency, epoch, clock, claim);
    }
    return this.expire(view.currency, epoch, clock, claim);
  }
  private journeyKind(): NativeJourneyKindV1 {
    return journeyKindV1({ aggregate: this.#aggregatePlan !== undefined, paidTip: this.paidTip !== undefined,
      pda: this.paidTip?.pdaAuthorization !== undefined });
  }
  /** An expired journey (no claim admitted in its windows): with rent recovery it climbs the
   * cleanup ladder like a collected one, holding no claim or tip terms. */
  private expire(config: Currency, epoch: CleanupEpoch, clock: { unixTimestamp: bigint }, claim: Address): Promise<ClientState> {
    return this.options.recoverRent ? this.cleanUp("expired", config, epoch, clock, claim) : Promise.resolve("expired");
  }
  /** The accounts of this journey's cleanup ladder it can derive from its journal and still
   * holds, read together at the journal's fence. */
  private async heldAccounts(phase: "collected" | "expired", config: Currency, epoch: CleanupEpoch, claim: Address) {
    const state = this.state();
    const verification = state.transcript ? await this.pda("native-proof", addrBytes(this.options.currency),
      addrBytes(this.options.epoch), addrBytes(this.options.signer.address), raw(state.transcript)) : undefined;
    /** The account's address, when the journal can derive it. */
    const derive = async (account: NativeCleanupAccountV1): Promise<Address | undefined> => {
      switch (account) {
        case "proof": return verification;
        case "root-path": return verification && state.commitment
          ? (await this.aggregatePath(config, epoch, verification)).membership : undefined;
        case "tip": return deriveNativeTipV1(claim, PROGRAM);
        case "claim": return claim;
        case "root": return state.commitment ? deriveNativeRootV1(PROGRAM, this.options.epoch, this.aggregate().value) : undefined;
        case "commitment": return state.commitment
          ? this.pda("native-commit", addrBytes(this.options.epoch), raw(state.commitment)) : undefined;
        case "prework": return deriveNativePdaWorkConsentV1(PROGRAM, this.options.currency, this.options.epoch, this.options.recipient);
      }
    };
    const candidates = new Map<NativeCleanupAccountV1, Address>();
    for (const account of cleanupAccountsV1(this.journeyKind())) {
      // An expired journey admitted no claim, so it has no claim or tip terms.
      if (phase === "expired" && (account === "claim" || account === "tip")) continue;
      const address = await derive(account);
      if (address) candidates.set(account, address);
    }
    const held = new Map<NativeCleanupAccountV1, HeldAccount>();
    if (candidates.size === 0) return held;
    const read = await readFencedAccountsV1(this.options.rpc, [...candidates.values()], "confirmed",
      this.readOptions().minContextSlot);
    [...candidates].forEach(([account, address], index) => {
      const data = decodeMiningAccountV1<Record<string, unknown>>(CLEANUP_ACCOUNT_TYPES[account], read.value[index]);
      if (data) held.set(account, { address, data });
    });
    return held;
  }
  /** One rung of the cleanup ladder: the next close this journey may send now, or what it
   * waits for, or that it is done (`closed` once collected, `expired` otherwise). */
  private async cleanUp(phase: "collected" | "expired", config: Currency, epoch: CleanupEpoch,
    clock: { unixTimestamp: bigint }, claim: Address): Promise<ClientState> {
    const state = this.state();
    if (phase === "collected" && this.cleanupMode === "atomic-direct-v1" && state.transcript && "seed" in epoch) {
      // The atomic cleanup reads its three accounts at finalized itself; a partly cleaned
      // journey (or an unsigned refusal) continues down the ladder one close at a time.
      const result = await this.submitDirectCleanup(await this.pda("native-proof", addrBytes(this.options.currency),
        addrBytes(this.options.epoch), addrBytes(this.options.signer.address), raw(state.transcript)), claim, epoch);
      if (result !== null) return result;
    }
    const held = await this.heldAccounts(phase, config, epoch, claim);
    // A closed epoch's deadline is gone with its account (it closed after its proof window):
    // the held accounts carry it, the pre-work receipt as its own proofDeadline.
    const proofDeadline = "proofDeadline" in epoch ? epoch.proofDeadline
      : BigInt((held.get("prework")?.data.proofDeadline ?? [...held.values()][0]?.data.expires ?? clock.unixTimestamp) as bigint);
    const step = nextCloseV1(this.journeyKind(), new Set(held.keys()), clock.unixTimestamp, proofDeadline, phase);
    if (!step.next) return step.waiting ? "waiting-finality" : phase === "collected" ? "closed" : "expired";
    return this.submit(CLOSE_ACTIONS[step.next], this.closeInstruction(step.next, held.get(step.next)!));
  }
  /** The close instruction of one ladder account, refunding the rent to whoever the program
   * names (the proof progress: this journey's payer). */
  private closeInstruction(account: NativeCleanupAccountV1, held: HeldAccount): Instruction {
    const common = { currency: this.options.currency, instructions: INSTRUCTIONS };
    const refund = held.data.rentRecipient as Address;
    switch (account) {
      case "root-path": return this.program.instruction.closeNativeRootPath({ accounts: { ...common,
        membership: held.address, refund: held.data.authority as Address } });
      case "proof": return this.program.instruction.closeNativeProof({ accounts: { ...common,
        verification: held.address, refund: this.options.signer.address } });
      case "tip": return this.program.instruction.closeNativeTip({ accounts: { ...common, tipTerms: held.address, refund } });
      case "claim": return this.program.instruction.closeNativeClaim({ accounts: { ...common, claim: held.address, refund } });
      case "root": return this.program.instruction.closeNativeRoot({ accounts: { ...common, root: held.address, refund } });
      case "commitment": return this.program.instruction.closeNativeCommitment({ accounts: { ...common,
        commitment: held.address, refund } });
      case "prework": return this.program.instruction.closeNativePdaWork({ accounts: { ...common, receipt: held.address, refund } });
    }
  }
  private async tickLocked(): Promise<ClientState> {
    // Reload under the process lock: a restarted or concurrent caller cannot
    // overwrite the last durable transaction prepared by its predecessor.
    this.checkpoint = await this.store.load(this.state().binding);
    const state = this.state();
    if (state.failure)
      throw new Error(`Retained transaction failure: ${state.failure}`);
    if (state.paused === true) return "paused";
    if (this.options.deployment?.admissionDue) await this.admitForAction();
    if (this.initialReadFence > BigInt(state.minimumContextSlot ?? "0")) {
      state.minimumContextSlot = this.initialReadFence.toString();
      await this.store.save(state);
    }
    const claim = await this.pda(
      "native-claim",
      addrBytes(this.options.epoch),
      addrBytes(this.options.recipient),
    );
    const view = await this.observe([claim]);
    // A close seen at confirmed counts once a finalized read shows it too.
    if (view.epochClosed && !this.#epochClosed) {
      const request = { epoch: this.options.epoch, epochNumber: this.#epochNumber, clock: false as const };
      const settled = this.options.deployment
        ? await this.options.deployment.snapshot(this.readOptions("finalized").minContextSlot, request)
        : await readNativeSnapshotV1(this.options.rpc, this.options.currency, this.readOptions("finalized").minContextSlot,
          { ...request, commitment: "finalized" });
      if (!settled.epochClosed) return "pending";
      this.#epochClosed = true;
    }
    if (this.#epochClosed) return this.finishClosedEpoch(view, claim);
    if (state.pending) {
      const tx = await this.miningTransactions(state.pending.action);
      const epoch = view.epoch!;
      const clock = view.clock!;
      const action = state.pending.action;
      const proofAction =
        action === "begin" ||
        action === "admit" ||
        action.startsWith("upload:") ||
        action.startsWith("advance:") || action.startsWith("root-path");
      const mayResend =
        action === "commit"
          ? clock.unixTimestamp < epoch.commitDeadline
          : proofAction
            ? clock.unixTimestamp < epoch.proofDeadline
            : true;
      await tx.reconcile(mayResend);
      return state.pending ? "pending" : "submitted";
    }
    const config = view.currency, epoch = view.epoch!, clock = view.clock!;
    const claimed = decodeMiningAccountV1<IdlAccounts<Solana>["nativeClaim"]>("nativeClaim", view.accounts.get(claim));
    const existingClaim = claimed ? { exists: true as const, data: claimed } : { exists: false as const };
    if (existingClaim.exists && existingClaim.data.collected === 1n) {
      const finalClaimRead =
        await this.program.account.nativeClaim.fetchNullableAndContext(
          claim,
          this.readOptions("finalized"),
        );
      const finalClaim = finalClaimRead.account;
      if (!finalClaim.exists || finalClaim.data.collected !== 1n)
        return "pending";
      const previous = BigInt(state.minimumContextSlot ?? "0");
      let fence=finalClaimRead.context.slot>previous?finalClaimRead.context.slot:previous;
      if(this.paidTip) {
        if(finalClaim.data.admitted!==2n)throw new Error("Stored paid-tip route differs: direct claim");
        const termsRead=await this.program.account.nativeTip.fetchNullableAndContext(
          await deriveNativeTipV1(claim,PROGRAM),{commitment:"finalized",minContextSlot:fence});
        const terms=termsRead.account;
        if(terms.exists) {
          const plan=this.paidTip;
          if(terms.data.currency!==this.options.currency || terms.data.epoch!==this.options.epoch
            || terms.data.claim!==claim || terms.data.recipient!==this.options.recipient
            || terms.data.tip!==plan.amount || terms.data.paidTo!==(plan.payee??(plan.pdaAuthorization?this.options.recipient:this.options.signer.address))
            || terms.data.settled!==1n)throw new Error("Stored paid-tip route differs from immutable journey");
        } else if(!state.collected) {
          throw new Error("Stored paid-tip route differs: no finalized terms for a fresh journey");
        }
        if(termsRead.context.slot>fence)fence=termsRead.context.slot;
      }
      state.minimumContextSlot=fence.toString();
      state.collected = true;
      await this.store.save(state);
    }
    if (state.collected) {
      if (!this.options.recoverRent) return "collected";
      if (!state.transcript || !state.commitment)
        throw new Error("Missing rent-recovery transcript");
      return this.cleanUp("collected", config, epoch, clock, claim);
    }
    if (existingClaim.exists && (existingClaim.data.admitted === 1n || existingClaim.data.admitted === 2n)) {
      if (clock.unixTimestamp < epoch.proofDeadline) return "waiting-finality";
      const mintAccount = await this.options.rpc
        .getAccountInfo(config.mint, {
          encoding: "base64",
          ...this.readOptions(),
        })
        .send();
      if (!mintAccount.value)
        throw new Error("Configured token mint is absent");
      const tokenProgram = mintAccount.value.owner;
      const destination = (
        await getProgramDerivedAddress({
          programAddress: ASSOCIATED,
          seeds: [
            addrBytes(this.options.recipient),
            addrBytes(tokenProgram),
            addrBytes(config.mint),
          ],
        })
      )[0];
      if (existingClaim.data.admitted===2n) {
        const plan=this.paidTip;
        if(!plan)throw new Error("Paid claim requires its exact immutable paid-tip journey");
        const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
        const terms=(await this.program.account.nativeTip.fetch(tipTerms,this.readOptions())).data;
        const paidTo=plan.payee??(plan.pdaAuthorization?this.options.recipient:this.options.signer.address);
        if(terms.currency!==this.options.currency || terms.epoch!==this.options.epoch || terms.claim!==claim
          || terms.tip!==plan.amount || terms.recipient!==this.options.recipient || terms.paidTo!==paidTo)
          throw new Error("Stored paid-tip route differs from immutable journey");
        const ata=async(owner:Address)=>(await getProgramDerivedAddress({programAddress:ASSOCIATED,
          seeds:[addrBytes(owner),addrBytes(tokenProgram),addrBytes(config.mint)]}))[0];
        const payeeDestination=paidTo===this.options.recipient?PROGRAM:await ata(paidTo);
        const preparation=[getCreateAssociatedTokenIdempotentInstruction({payer:this.options.signer,
          ata:destination,owner:this.options.recipient,mint:config.mint,tokenProgram})];
        if(paidTo!==this.options.recipient)preparation.push(getCreateAssociatedTokenIdempotentInstruction({
          payer:this.options.signer,ata:payeeDestination,owner:paidTo,mint:config.mint,tokenProgram}));
        return this.submit("collect",this.program.instruction.collectNativeTip({accounts:{
          payer:this.options.signer.address,currency:this.options.currency,epoch:this.options.epoch,
          claim,tipTerms,supply:config.supply,tokenGateProgram:TOKEN_GATE,mint:config.mint,
          destination,payeeDestination,tokenProgram,instructions:INSTRUCTIONS,
        }}),preparation);
      }
      if(this.paidTip)throw new Error("Existing direct claim cannot be relabeled as paid");
      return this.submit(
        "collect",
        this.program.instruction.collectNativeClaim({
          accounts: {
            instructions: INSTRUCTIONS,
            payer: this.options.signer.address,
            currency: this.options.currency,
            epoch: this.options.epoch,
            claim,
            mint: config.mint,
            supply: config.supply,
            tokenGateProgram: TOKEN_GATE,
            recipient: this.options.recipient,
            destination,
            tokenProgram,
            associatedTokenProgram: ASSOCIATED,
            systemProgram: SYSTEM,
          },
        }),
      );
    }
    // The epoch ended before this claim was admitted (for example while the worker was
    // stopped): its work can never complete; with rent recovery it closes what it holds.
    if (clock.unixTimestamp >= epoch.proofDeadline) return this.expire(config, epoch, clock, claim);
    if (!new Uint8Array(epoch.seed).some(Boolean))
      throw new Error("Native epoch has no immutable seed");
    if(this.paidTip?.pdaAuthorization) await this.requirePdaWorkConsent(config,epoch);
    if (!this.lease)
      throw new Error("Native computation requires its active journey lease");
    const miner = new NativeMiner(
      this.options.minerExecutable,
      join(this.options.directory, "values"),
      this.lease,
      this.options.abortSignal,
    );
    if (!state.commitment) {
      if (clock.unixTimestamp >= epoch.commitDeadline) return this.expire(config, epoch, clock, claim);
      await this.admitForAction();
      await this.admitWorkBudget("commit");
      const computed = await miner.run(this.statement(config, epoch));
      state.commitment = textField(computed.get("result"), "commitment");
      await this.store.save(state);
    }
    const commitment = this.#aggregatePlan
      ? await deriveNativeRootV1(PROGRAM,this.options.epoch,this.aggregate().value)
      : await this.pda("native-commit",addrBytes(this.options.epoch),raw(state.commitment));
    if(this.#aggregatePlan) {
      const prepared=this.aggregate();
      const registered=await this.program.account.nativeRoot.fetchNullable(commitment,this.readOptions());
      if(registered.exists) {
        if(registered.data.currency!==this.options.currency || registered.data.epoch!==this.options.epoch || registered.data.registered!==1n
          || hex(new Uint8Array(registered.data.value))!==hex(prepared.value))throw new Error("Recorded aggregate root differs");
        const settled=await this.program.account.nativeRoot.fetchNullableAndContext(commitment,this.readOptions("finalized"));
        if(!settled.account.exists)return "pending";
        if(settled.account.data.currency!==this.options.currency || settled.account.data.epoch!==this.options.epoch
          || settled.account.data.registered!==1n || hex(new Uint8Array(settled.account.data.value))!==hex(prepared.value))
          throw new Error("Finalized aggregate root differs");
        const previous=BigInt(state.minimumContextSlot??"0");
        state.minimumContextSlot=(settled.context.slot>previous?settled.context.slot:previous).toString();
        await this.store.save(state);
      } else {
        if(clock.unixTimestamp>=epoch.commitDeadline)return this.expire(config, epoch, clock, claim);
        const accounts={instructions:INSTRUCTIONS,payer:this.options.signer.address,currency:this.options.currency,
          epoch:this.options.epoch,root:commitment,systemProgram:SYSTEM};
        return this.submit("commit",prepared.commitments
          ?this.program.instruction.recordNativeLeaves(Array.from(prepared.value),prepared.commitments.map(value=>Array.from(value)),{accounts})
          :this.program.instruction.recordNativeRoot(Array.from(prepared.value),{accounts}));
      }
    } else {
    const existingCommit =
      await this.program.account.nativeCommitment.fetchNullable(commitment, {
        ...this.readOptions(),
      });
    if (!existingCommit.exists) {
      if (clock.unixTimestamp >= epoch.commitDeadline) return this.expire(config, epoch, clock, claim);
      return this.submit(
        "commit",
        this.program.instruction.recordCommitment(
          Array.from(raw(state.commitment)),
          {
            accounts: {
              instructions: INSTRUCTIONS,
              payer: this.options.signer.address,
              currency: this.options.currency,
              epoch: this.options.epoch,
              commitment,
              systemProgram: SYSTEM,
            },
          },
        ),
      );
    }
    }
    if (clock.unixTimestamp < epoch.commitDeadline) return "committed";
    if (!state.proofData) {
      const boundary = await this.finalizedBoundaries(epoch);
      if (!boundary) return "waiting-boundary";
      await this.admitForAction();
      await this.admitWorkBudget("begin");
      const rows = await miner.run(
        this.statement(config, epoch),
        boundary,
        epoch.commitDeadline,
      );
      if (textField(rows.get("result"), "commitment") !== state.commitment)
        throw new Error("Native checkpoint commitment differs");
      const little = (value: string, width: number) =>
        Buffer.from(
          value.replace(/^0x/, "").padStart(width * 2, "0"),
          "hex",
        ).reverse();
      const hint = rows.get("prime")?.hint;
      if (
        typeof hint !== "number" ||
        !Number.isSafeInteger(hint) ||
        hint < 0 ||
        hint > 65535
      )
        throw new Error("Invalid native prime hint");
      state.hint = hint;
      const data = concat(
        little(`0x${hex(new Uint8Array(config.modulus))}`, 256),
        little(textField(rows.get("base"), "g"), 256),
        little(textField(rows.get("release"), "y"), 256),
        little(textField(rows.get("proof"), "pi"), 256),
        little(textField(rows.get("prime"), "prime"), 32),
        new Uint8Array(getU64Encoder().encode(config.squarings)),
        new Uint8Array(getU64Encoder().encode(64n)),
        new Uint8Array(config.genesis),
        addrBytes(this.options.currency),
        addrBytes(this.options.recipient),
      );
      if (data.length !== NATIVE_PROOF_BYTES)
        throw new Error("Invalid native proof payload length");
      state.proofData = hex(data);
      const hintBytes = new Uint8Array([hint >> 8, hint & 255]);
      state.transcript = hex(
        keccak_256(
          concat(
            utf8("Coremine-solana-proof-v1"),
            addrBytes(PROGRAM),
            addrBytes(this.options.currency),
            addrBytes(this.options.epoch),
            addrBytes(this.options.recipient),
            hintBytes,
            data,
          ),
        ),
      );
      await this.store.save(state);
    }
    if (state.hint === undefined || !state.transcript)
      throw new Error("Incomplete native proof checkpoint");
    const verification = await this.pda(
      "native-proof",
      addrBytes(this.options.currency),
      addrBytes(this.options.epoch),
      addrBytes(this.options.signer.address),
      raw(state.transcript),
    );
    const current = await this.program.account.nativeVerification.fetchNullable(
      verification,
      this.readOptions(),
    );
    if (!current.exists)
      return this.submit(
        "begin",
        this.program.instruction.beginNativeProof(
          Array.from(raw(state.transcript)),
          this.options.recipient,
          state.hint,
          {
            accounts: {
              instructions: INSTRUCTIONS,
              payer: this.options.signer.address,
              currency: this.options.currency,
              epoch: this.options.epoch,
              verification,
              helper: await this.helperAccount(),
              systemProgram: SYSTEM,
            },
          },
        ),
      );
    if (current.data.core.length < BigInt(NATIVE_PROOF_BYTES)) {
      const offset = Number(current.data.core.length);
      const data = raw(state.proofData);
      return this.submit(
        `upload:${offset}`,
        this.program.instruction.writeNativeProof(
          BigInt(offset),
          data.slice(offset, offset + NATIVE_PROOF_UPLOAD_BYTES),
          {
            accounts: {
              instructions: INSTRUCTIONS,
              currency: this.options.currency,
              authority: this.options.signer.address,
              verification,
            },
          },
        ),
      );
    }
    if (current.data.core.verified === 0n) {
      // CLAIM_ADVANCE_MODE=batched (default) packs each verifier transaction up to the
      // per-step envelope by the measured cost model (advance-planner.ts); `legacy` sends the
      // default 3-round / 8-bit steps. Both run the same proven phase machine.
      const accounts = { instructions: INSTRUCTIONS, currency: this.options.currency,
        epoch: this.options.epoch, verification };
      const step = nextAdvanceStep(current.data.core, advanceModeFromEnv());
      return this.submit(
        `advance:${current.data.sequence}`,
        step.work === undefined
          ? this.program.instruction.advanceNativeProof(current.data.sequence, { accounts })
          : this.program.instruction.advanceNativeProofBatch(current.data.sequence, BigInt(step.work), { accounts }),
      );
    }
    if(this.#aggregatePlan) {
      const path=await this.aggregatePath(config,epoch,verification);
      const membership=await this.program.account.nativeRootPath.fetchNullable(path.membership,this.readOptions());
      if(!membership.exists)return this.submit("root-path-begin",this.program.instruction.beginNativeRootPath(
        Array.from(path.binding),this.#aggregatePlan.position,BigInt(path.siblings.length),Array.from(path.pathHash),
        this.paidTip?.amount??0n,this.paidTip?.payee??null,{accounts:{payer:this.options.signer.address,currency:this.options.currency,
          epoch:this.options.epoch,root:path.root,verification,membership:path.membership,systemProgram:SYSTEM,instructions:INSTRUCTIONS}}));
      const stored=membership.data;
      if(stored.currency!==this.options.currency || stored.epoch!==this.options.epoch || stored.verification!==verification
        || stored.recipient!==this.options.recipient || stored.authority!==this.options.signer.address || stored.root!==path.root
        || hex(new Uint8Array(stored.binding))!==hex(path.binding) || hex(new Uint8Array(stored.pathHash))!==hex(path.pathHash)
        || stored.position!==this.#aggregatePlan.position || stored.length!==BigInt(path.siblings.length)
        || stored.cursor>stored.length || stored.tip!==(this.paidTip?.amount??0n)
        || stored.payeePresent!==(this.paidTip?.payee?1:0) || stored.payee!==(this.paidTip?.payee??SYSTEM))
        throw new Error("Aggregate membership domain/terms/cursor differs");
      if(stored.ready===0) {
        const writes=buildNativeRootPathWritesV1(this.program,{authority:this.options.signer.address,currency:this.options.currency,
          membership:path.membership,instructions:INSTRUCTIONS},path.siblings,Number(stored.cursor));
        if(!writes.length)throw new Error("Incomplete aggregate membership at final cursor");
        return this.submit(`root-path:${stored.cursor}`,writes[0]);
      }
      const accounts={payer:this.options.signer.address,currency:this.options.currency,epoch:this.options.epoch,
        verification,membership:path.membership,claim,helper:await this.helperAccount(),systemProgram:SYSTEM,instructions:INSTRUCTIONS};
      if(this.paidTip?.pdaAuthorization)return this.submitPdaRootAdmission(config,epoch,{...accounts,
        tipTerms:await deriveNativeTipV1(claim,PROGRAM),consent:await deriveNativePdaTipConsentV1(claim,PROGRAM)});
      if(this.paidTip) {
        if(!this.precomputeConsent)throw new Error("Missing actual recipient precompute consent");
        const consent=buildNativeTipConsentV1(this.options.recipient,nativeTipAuthorizationHashV1(path.domain,this.paidTip.amount,this.paidTip.payee),this.precomputeConsent);
        return this.submit("admit",this.program.instruction.admitNativeRootTip(this.paidTip.amount,this.paidTip.payee,
          {accounts:{...accounts,tipTerms:await deriveNativeTipV1(claim,PROGRAM),recipientAuthority:PROGRAM}}),[consent]);
      }
      return this.submit("admit",this.program.instruction.admitNativeRootProof({accounts}));
    }
    if(this.paidTip?.pdaAuthorization) {
      const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
      const consent=await deriveNativePdaTipConsentV1(claim,PROGRAM);
      return this.submitPdaAdmission(config,{payer:this.options.signer.address,currency:this.options.currency,
        epoch:this.options.epoch,verification,commitment,claim,tipTerms,consent});
    }
    if(this.paidTip) {
      const plan=this.paidTip;
      const tipTerms=await deriveNativeTipV1(claim,PROGRAM);
      const placeholder=this.program.instruction.checkEpochAdvance({accounts:{currency:this.options.currency,
        latestEpoch:PROGRAM,slotHashes:SLOT_HASHES}});
      const bundle=buildNativeTipAdmissionInstructionsV1(this.program,{genesis:new Uint8Array(config.genesis),
        miningProgram:PROGRAM,currency:this.options.currency,epoch:this.options.epoch,number:epoch.number,
        recipient:this.options.recipient},plan.amount,plan.payee,config.epochBudget,{
          payer:this.options.signer.address,currency:this.options.currency,epoch:this.options.epoch,
          verification,commitment,claim,tipTerms,recipientAuthority:null,systemProgram:SYSTEM,instructions:INSTRUCTIONS,
        },placeholder,this.precomputeConsent);
      return this.submit("admit",bundle[bundle.length-1],bundle.slice(0,-2));
    }
    return this.submit(
      "admit",
      this.program.instruction.admitNativeProof({
        accounts: {
          instructions: INSTRUCTIONS,
          payer: this.options.signer.address,
          currency: this.options.currency,
          epoch: this.options.epoch,
          verification,
          commitment,
          claim,
          helper: await this.helperAccount(),
          systemProgram: SYSTEM,
        },
      }),
    );
  }

  /**
   * The recipient's helper record for this payer, or the program ID (an absent
   * optional account) when the payer is the recipient and needs none. A payer
   * that is not the recipient must hold a record the recipient signed with
   * `register_helper`; the program refuses the proof without it.
   */
  private async helperAccount(): Promise<Address> {
    if (this.options.signer.address === this.options.recipient) return PROGRAM;
    return this.pda(
      "native-helper",
      addrBytes(this.options.currency),
      addrBytes(this.options.recipient),
      addrBytes(this.options.signer.address),
    );
  }
}
