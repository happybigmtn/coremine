// Claim cadence schedule and claim cost model: the reference implementation of
// docs/claim-cadence-design.md (§1.2 schedule, §2 cost model). One source of truth for the
// worker status, the read-only `quote` action and the mining page.
//
// Everything except `loadClaimCostInputs` is pure. The loader only reads (fee quotes, recent
// prioritization fees, rent minimums, Mine accounts); it never signs or sends.
//
// Rulings folded in (CEO and Design, 2026-10-27): the setting is allowed on every network
// (every_epoch stays the default); a new setting applies from the next round and never adds a
// claim beyond N within the chain day that spans the change; the chain day (86,400 s offset
// per recipient) is authoritative and the UI only localizes the unix boundaries returned here;
// shareForfeited = 1 - n_d / measured epochs per day; no reward comparison without a price,
// the mainnet-beta price source is reserved for G (no default), the devnet view is gas only, and
// warnings are advisory (never block).
import {
  EXPONENT_BITS, LEGACY_BITS_PER_STEP, LEGACY_ROUNDS_PER_STEP, MEASURED_COST_MODEL, PRIMALITY_ROUNDS,
  primalityWork, type AdvanceCostModel, type AdvanceMode,
} from "./advance-planner.js";
import {
  NATIVE_PROOF_BYTES, NATIVE_PROOF_STEPS, NATIVE_PROOF_STEP_COMPUTE_UNITS, NATIVE_PROOF_UPLOAD_BYTES,
} from "./native-constants.js";

// ---------------------------------------------------------------------------------------------
// Setting and schedule (§1)

export * from "./cadence.js";
import { EVERY_EPOCH_GRID, chainDayStart, slotOf, slotStart, nextChainDayBoundary, nextSlotBoundary,
  claimsUsedInChainDay, normalizeClaimsPerDay, type ClaimsPerDay, type CadenceState } from "./cadence.js";
const gridOf = (setting: ClaimsPerDay) => typeof setting === "number" ? setting : EVERY_EPOCH_GRID;
const floorDiv = (a: bigint, b: bigint) => a >= 0n ? a / b : -((-a + b - 1n) / b);
const ceilDiv = (a: bigint, b: bigint) => -floorDiv(-a, b);

// ---------------------------------------------------------------------------------------------
// Transactions per claim (§2.2), derived from the advance planner and the IDL constants

export interface CountSummary { min: number; mean: number; p95: number; max: number }
export interface TxCountEstimate {
  fixed: number;
  advance: CountSummary;
  total: CountSummary;
  starterExtra: number;
  cleanupFallbackExtra: number;
  source: "planner" | "legacy-constants";
}
export const UPLOADS_PER_CLAIM = Math.ceil(NATIVE_PROOF_BYTES / NATIVE_PROOF_UPLOAD_BYTES);
/** commit + begin + uploads + admit + collect + atomic cleanup. */
export const FIXED_TXS_PER_CLAIM = 1 + 1 + UPLOADS_PER_CLAIM + 1 + 1 + 1;

function summarize(dist: Map<number, number>): CountSummary {
  const keys = [...dist.keys()].sort((a, b) => a - b);
  let mean = 0, acc = 0, p95 = keys.at(-1)!;
  for (const k of keys) mean += k * dist.get(k)!;
  for (const k of keys) { acc += dist.get(k)!; if (acc >= 0.95 - 1e-12) { p95 = k; break; } }
  return { min: keys[0]!, mean, p95, max: keys.at(-1)! };
}
/** Exact distribution of the advance transaction count. Primality and the bind and residual
 * steps are fixed; the combined phase packs exponent positions greedily (as `combinedWork`)
 * into transactions of at most `maxOps` Montgomery operations, a position costing 2 when a bit
 * of ℓ or r is set (probability 3/4 for random exponents) and 1 otherwise. */
export function advanceTxDistribution(mode: AdvanceMode, model: AdvanceCostModel = MEASURED_COST_MODEL): Map<number, number> {
  if (mode === "legacy") {
    const fixed = 1 + Math.ceil(PRIMALITY_ROUNDS / LEGACY_ROUNDS_PER_STEP) + 1 + Math.ceil(EXPONENT_BITS / LEGACY_BITS_PER_STEP);
    return new Map([[fixed, 1]]);
  }
  let primality = 0;
  for (let round = 0; round < PRIMALITY_ROUNDS; primality++) round += primalityWork(round, model);
  const maxOps = Math.floor((model.envelope - model.overhead - model.combinedFixed) / model.montgomeryOp);
  if (maxOps < 2) throw new Error("The cost model leaves no room for a two-operation exponent bit");
  // state: ops in the open transaction -> Map<transactions so far, probability>
  let states = new Map<number, Map<number, number>>([[0, new Map([[0, 1]])]]);
  const add = (into: Map<number, Map<number, number>>, ops: number, count: number, p: number) => {
    const row = into.get(ops) ?? new Map<number, number>();
    row.set(count, (row.get(count) ?? 0) + p);
    into.set(ops, row);
  };
  for (let position = 0; position < EXPONENT_BITS; position++) {
    const next = new Map<number, Map<number, number>>();
    for (const [ops, row] of states) for (const [count, p] of row) for (const [cost, q] of [[1, 0.25], [2, 0.75]] as const) {
      if (ops > 0 && ops + cost <= maxOps) add(next, ops + cost, count, p * q);
      else add(next, cost, count + 1, p * q);
    }
    states = next;
  }
  const dist = new Map<number, number>();
  for (const row of states.values()) for (const [count, p] of row) {
    const total = 1 + primality + 1 + count;
    dist.set(total, (dist.get(total) ?? 0) + p);
  }
  return dist;
}
const countEstimates = new Map<string, TxCountEstimate>();
export function estimateTxsPerClaim(mode: AdvanceMode, model: AdvanceCostModel = MEASURED_COST_MODEL): TxCountEstimate {
  const key = JSON.stringify([mode, model]);
  const cached = countEstimates.get(key);
  if (cached) return structuredClone(cached);
  const advance = summarize(advanceTxDistribution(mode, model));
  const shift = (s: CountSummary): CountSummary =>
    ({ min: s.min + FIXED_TXS_PER_CLAIM, mean: s.mean + FIXED_TXS_PER_CLAIM, p95: s.p95 + FIXED_TXS_PER_CLAIM, max: s.max + FIXED_TXS_PER_CLAIM });
  const result: TxCountEstimate = { fixed: FIXED_TXS_PER_CLAIM, advance, total: shift(advance), starterExtra: 2, cleanupFallbackExtra: 2,
    source: mode === "legacy" ? "legacy-constants" : "planner" };
  countEstimates.set(key, result);
  return structuredClone(result);
}
/** Legacy advance count must equal the IDL's step count. */
export const LEGACY_ADVANCE_STEPS = NATIVE_PROOF_STEPS;

// ---------------------------------------------------------------------------------------------
// Cost model inputs and quote (§2)

export type Network = "devnet" | "mainnet-beta";
export interface PriorityQuote { p75MicroLamports: bigint; capMicroLamports: bigint; effectiveMicroLamports: bigint; capped: boolean; sampledAtMs: number }
export interface ComputeUnitProfile { advance: number; nonAdvance: number[]; extraTx: number; source: "journal" | "upper-bound" }
export interface RewardQuote {
  nextEpochBudget: bigint; era: bigint; decimals: number; symbol: string;
  meanClaimants: number; claimantsSource: "trailing" | "none"; epochsPerDay: number;
}
export interface RentQuote {
  refundablePerClaimLamports: bigint; parts: { commitment: bigint; verification: bigint; claim: bigint };
  holdSeconds: number; ataOneOffLamports: bigint;
}
/** Pluggable. Devnet: none. Mainnet: RESERVED FOR G, no default source. */
export interface PriceQuote { lamportsPerWholeToken: bigint; source: string; asOfMs: number }
export type PriceSource = () => Promise<PriceQuote | null>;
export interface ScheduleContext { now: bigint; phase: bigint; state?: CadenceState }
export interface ClaimCostInputsV1 {
  version: 1; network: Network; mode: AdvanceMode;
  txs: TxCountEstimate; signaturesPerTx: number; lamportsPerSignature: bigint;
  priority: PriorityQuote; cu: ComputeUnitProfile; rent: RentQuote; reward: RewardQuote;
  price: PriceQuote | null; starterFraction: number;
}
export interface LamportRange { expected: bigint; worst: bigint }
export type CostWarningCode = "REWARD_BELOW_GAS" | "REWARD_BELOW_GAS_AT_CAP" | "NO_REWARD" | "CLAIMANTS_UNKNOWN"
  | "UNPRICED" | "ATA_ONE_OFF" | "PRIORITY_CAPPED";
export interface CostWarning { code: CostWarningCode; level: "warn" | "info"; blocking: false; detail: string }
export interface CadenceQuoteV1 {
  setting: ClaimsPerDay; network: Network;
  claimsPerDay: number;
  txsPerClaim: CountSummary;
  lamportsPerClaim: LamportRange;
  lamportsPerDay: LamportRange;
  oneOffLamports: bigint;
  /** Core base units; null on devnet or without a price (gas-only view). */
  rewardPerClaimBaseUnits: bigint | null;
  rewardPerDayBaseUnits: bigint | null;
  /** Gas expressed in Core base units at the configured price; null without a price. */
  gasPerClaimInRewardUnits: bigint | null;
  gasPerDayInRewardUnits: bigint | null;
  shareForfeited: number;
  computeSavedFraction: number;
  rentHeldPerClaimLamports: bigint;
  rentHoldSeconds: number;
  peakRentHeldLamports: bigint;
  /** Unix seconds; the UI localizes them. */
  nextChainDayBoundary: bigint;
  nextRoundBoundary: bigint;
  roundBoundariesThisChainDay: bigint[];
  claimsUsedThisChainDay: number;
  warnings: CostWarning[];
}

const priorityLamports = (cu: number, micro: bigint) => (BigInt(cu) * micro + 999_999n) / 1_000_000n;
function ratio(value: number): [bigint, bigint] {
  if (!Number.isFinite(value) || value < 0) throw new Error("cost factors must be finite and nonnegative");
  const [text, exponent = "0"] = value.toString().split("e");
  const [whole, fraction = ""] = text!.split(".");
  const scale = fraction.length - Number(exponent);
  const n = BigInt(whole! + fraction);
  return scale >= 0 ? [n, 10n ** BigInt(scale)] : [n * 10n ** BigInt(-scale), 1n];
}
function scaled(amount: bigint, factor: number, roundUp = true): bigint {
  const [n, d] = ratio(factor);
  return roundUp ? ceilDiv(amount * n, d) : amount * n / d;
}
function weighted(parts: [bigint, number][]): bigint {
  let n = 0n, d = 1n;
  for (const [amount, factor] of parts) {
    const [a, b] = ratio(factor);
    n = n * b + amount * a * d; d *= b;
  }
  return ceilDiv(n, d);
}

/** Expected and worst lamports for one claim. */
export function lamportsPerClaim(inputs: ClaimCostInputsV1): LamportRange {
  const { txs, cu, priority } = inputs;
  const perSig = BigInt(inputs.signaturesPerTx) * inputs.lamportsPerSignature;
  const p = priority.effectiveMicroLamports, cap = priority.capMicroLamports;
  const nonAdvance = (micro: bigint) => cu.nonAdvance.reduce((sum, units) => sum + priorityLamports(units, micro), 0n);
  const starter = inputs.starterFraction * txs.starterExtra;
  const expected = weighted([[perSig, txs.total.mean + starter],
    [priorityLamports(cu.advance, p), txs.advance.mean], [nonAdvance(p), 1], [priorityLamports(cu.extraTx, p), starter]]);
  const extras = txs.starterExtra + txs.cleanupFallbackExtra;
  const worst = BigInt(txs.total.max + extras) * perSig + BigInt(txs.advance.max) * priorityLamports(cu.advance, cap)
    + nonAdvance(cap) + BigInt(extras) * priorityLamports(cu.extraTx, cap);
  return { expected, worst };
}

/** The quote for one setting (pure). */
export function quoteCadence(inputs: ClaimCostInputsV1, setting: ClaimsPerDay, schedule: ScheduleContext): CadenceQuoteV1 {
  const epochsPerDay = Math.max(0, Math.min(EVERY_EPOCH_GRID, inputs.reward.epochsPerDay));
  const claimsPerDay = setting === "paused" ? 0 : setting === "every_epoch" ? epochsPerDay : Math.min(setting, epochsPerDay);
  const perClaim = lamportsPerClaim(inputs);
  const scale = (x: bigint) => scaled(x, claimsPerDay);
  const { reward, rent, price } = inputs;
  const devnet = inputs.network === "devnet";
  const [claimants, claimantScale] = ratio(Math.max(1, reward.meanClaimants));
  const rewardPerClaim = reward.nextEpochBudget * claimantScale / claimants;
  const rewardPerClaimBaseUnits = devnet || !price ? null : rewardPerClaim;
  const rewardPerDayBaseUnits = devnet || !price ? null : scaled(rewardPerClaim, claimsPerDay, false);
  const unit = 10n ** BigInt(reward.decimals);
  const toCore = (lamports: bigint) => (price && !devnet ? ceilDiv(lamports * unit, price.lamportsPerWholeToken) : null);
  const gasPerClaimCore = toCore(perClaim.expected), gasWorstCore = toCore(perClaim.worst);
  const warnings: CostWarning[] = [];
  const warn = (code: CostWarningCode, level: "warn" | "info", detail: string) => warnings.push({ code, level, blocking: false, detail });
  if (!price || devnet) warn("UNPRICED", "info", devnet ? "devnet: gas only, no value" : "no reward price set; gas only, no reward comparison");
  else if (reward.nextEpochBudget > 0n) {
    if (gasPerClaimCore! > rewardPerClaim) warn("REWARD_BELOW_GAS", "warn", `expected gas ${gasPerClaimCore} > expected reward ${rewardPerClaim} ${reward.symbol} base units per claim`);
    else if (gasWorstCore! > rewardPerClaim) warn("REWARD_BELOW_GAS_AT_CAP", "info", `gas at the priority cap ${gasWorstCore} > reward ${rewardPerClaim} base units per claim`);
  }
  if (!devnet && price && reward.nextEpochBudget === 0n) warn("NO_REWARD", "warn", "the emission schedule pays nothing in this era");
  if (!devnet && price && reward.claimantsSource === "none") warn("CLAIMANTS_UNKNOWN", "info", "no finished epoch to average; reward is an upper bound");
  if (inputs.priority.capped) warn("PRIORITY_CAPPED", "info", `recent p75 ${inputs.priority.p75MicroLamports} µlamports/CU is above the cap ${inputs.priority.capMicroLamports}`);
  if (rent.ataOneOffLamports > 0n) warn("ATA_ONE_OFF", "info", `first collection creates the recipient token account (${rent.ataOneOffLamports} lamports, once)`);
  const spacing = claimsPerDay > 0 ? Math.max(86_400 / claimsPerDay, 900) : Infinity;
  const concurrent = claimsPerDay > 0 ? Math.min(3, Math.ceil(rent.holdSeconds / spacing)) : 0;
  const grid = gridOf(setting), { now, phase } = schedule;
  const dayStart = chainDayStart(now, phase);
  const firstSlot = slotOf(dayStart, grid, phase);
  return {
    setting, network: inputs.network, claimsPerDay,
    txsPerClaim: inputs.txs.total, lamportsPerClaim: perClaim,
    lamportsPerDay: { expected: scale(perClaim.expected), worst: scale(perClaim.worst) },
    oneOffLamports: rent.ataOneOffLamports,
    rewardPerClaimBaseUnits, rewardPerDayBaseUnits,
    gasPerClaimInRewardUnits: gasPerClaimCore,
    gasPerDayInRewardUnits: toCore(scale(perClaim.expected)),
    shareForfeited: epochsPerDay > 0 ? 1 - claimsPerDay / epochsPerDay : setting === "paused" ? 1 : 0,
    computeSavedFraction: epochsPerDay > 0 ? 1 - claimsPerDay / epochsPerDay : setting === "paused" ? 1 : 0,
    rentHeldPerClaimLamports: rent.refundablePerClaimLamports, rentHoldSeconds: rent.holdSeconds,
    peakRentHeldLamports: rent.refundablePerClaimLamports * BigInt(concurrent),
    nextChainDayBoundary: nextChainDayBoundary(now, phase),
    nextRoundBoundary: nextSlotBoundary(now, grid, phase),
    roundBoundariesThisChainDay: Array.from({ length: grid }, (_, i) => slotStart(firstSlot + BigInt(i), grid, phase)),
    claimsUsedThisChainDay: schedule.state ? claimsUsedInChainDay({ ...schedule.state, phase }, now) : 0,
    warnings,
  };
}
export const DEFAULT_OPTIONS: ClaimsPerDay[] = ["every_epoch", 48, 24, 12, 6, 4, 2, 1, "paused"];
export function quoteCadenceOptions(inputs: ClaimCostInputsV1, schedule: ScheduleContext,
  settings: ClaimsPerDay[] = DEFAULT_OPTIONS): CadenceQuoteV1[] {
  return settings.map((setting) => quoteCadence(inputs, normalizeClaimsPerDay(setting), schedule));
}

// ---------------------------------------------------------------------------------------------
// Read-only loader (§2.3). The reader is injected so the module stays free of RPC typing and
// tests can use fixtures; `worker.ts quote` supplies one built on its NativeRpc and Program.

export interface EpochRead { number: bigint; count: bigint; startTime: bigint; proofDeadline: bigint; minedByUs: boolean }
export interface CurrencyRead { epochBudget: bigint; eraLength: bigint; seededCount: bigint; latestEpoch: bigint; decimals: number; symbol: string }
export interface ClaimCostReader {
  network: Network;
  nowSeconds(): Promise<bigint>;
  /** getFeeForMessage of a one-signer, zero-priority message. */
  lamportsPerSignature(): Promise<bigint>;
  /** getRecentPrioritizationFees over the claim's writable accounts. */
  recentPrioritizationFees(): Promise<bigint[]>;
  rentExempt(size: number): Promise<bigint>;
  accountSizes(): { commitment: number; verification: number; claim: number; tokenAccount: number };
  recipientTokenAccountExists(): Promise<boolean>;
  currency(): Promise<CurrencyRead>;
  epoch(number: bigint): Promise<EpochRead | null>;
  /** Fraction of our recent journeys that sent epoch-start (journals), 0 when unknown. */
  starterFraction(): Promise<number>;
}
export const LAST_ERA = 76n;
export interface ClaimCostLoadOptions {
  mode: AdvanceMode; capMicroLamports: bigint; workWindow: number; proofWindow: number;
  sequentialWorkSeconds: number; seedFinalitySeconds: number; trailingEpochs?: number;
  priceSource?: PriceSource; nonAdvanceComputeUnits?: number[];
  /** Testable cache clock; production uses Date.now. */
  nowMs?: number;
  /** Invalidates currency and trailing reads as soon as the worker sees a new epoch. */
  latestEpoch?: bigint;
  programHash?: string;
}
interface CachedRead { until: number; value: Promise<unknown> }
const readerCaches = new WeakMap<ClaimCostReader, Map<string, CachedRead>>();
const rentCaches = new Map<string, Map<string, CachedRead>>();
function cached<T>(cache: Map<string, CachedRead>, key: string, now: number, ttl: number, read: () => Promise<T>): Promise<T> {
  const old = cache.get(key);
  // The cache key is owned by its typed call site below.
  if (old && old.until > now) return old.value as Promise<T>;
  const value = read();
  const entry = { until: now + ttl, value };
  cache.set(key, entry);
  void value.catch(() => { if (cache.get(key) === entry) cache.delete(key); });
  return value;
}
export async function loadClaimCostInputs(reader: ClaimCostReader, options: ClaimCostLoadOptions): Promise<ClaimCostInputsV1> {
  const k = options.trailingEpochs ?? 8;
  if (!Number.isSafeInteger(k) || k < 1 || k > 128 || options.capMicroLamports < 0n)
    throw new Error("invalid claim cost options");
  const ms = options.nowMs ?? Date.now();
  const cache = readerCaches.get(reader) ?? new Map<string, CachedRead>();
  readerCaches.set(reader, cache);
  const rentKey = options.programHash ? `${reader.network}:${options.programHash}` : undefined;
  const rentCache = rentKey ? rentCaches.get(rentKey) ?? new Map<string, CachedRead>() : cache;
  if (rentKey) rentCaches.set(rentKey, rentCache);
  const [now, lamportsPerSignature, fees, currency, ataExists, starterFraction] = await Promise.all([
    reader.nowSeconds(), cached(cache, "fee", ms, 3_600_000, () => reader.lamportsPerSignature()),
    cached(cache, "priority", ms, 60_000, () => reader.recentPrioritizationFees()),
    cached(cache, `currency:${options.latestEpoch ?? "unknown"}`, ms, 300_000, () => reader.currency()),
    cached(cache, "ata", ms, Infinity, async () => {
      const exists = await reader.recipientTokenAccountExists();
      if (!exists) queueMicrotask(() => cache.delete("ata"));
      return exists;
    }), reader.starterFraction()]);
  const sorted = [...fees].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const p75 = sorted[Math.floor(sorted.length * 0.75)] ?? 0n;            // transactions.ts:265-270
  const effective = p75 > options.capMicroLamports ? options.capMicroLamports : p75;
  const sizes = reader.accountSizes();
  const [commitment, verification, claim, tokenAccount] = await Promise.all([
    ...[sizes.commitment, sizes.verification, sizes.claim, sizes.tokenAccount]
      .map((size) => cached(rentCache, `rent:${size}`, ms, 86_400_000, () => reader.rentExempt(size)))]);
  const finished: EpochRead[] = [];
  for (let n = currency.latestEpoch; n > 0n && finished.length < k && currency.latestEpoch - n < BigInt(4 * k); n--) {
    const epoch = await cached(cache, `epoch:${n}`, ms, Infinity, async () => {
      const value = await reader.epoch(n);
      if (!value || value.proofDeadline > now) queueMicrotask(() => cache.delete(`epoch:${n}`));
      return value;
    });
    if (epoch && epoch.proofDeadline <= now) finished.push(epoch);
  }
  const meanClaimants = finished.length === 0 ? 1
    : finished.reduce((sum, e) => sum + Number(e.count) + (e.minedByUs ? 0 : 1), 0) / finished.length;
  const starts = finished.map((e) => Number(e.startTime)).sort((a, b) => a - b);
  const gap = starts.length > 1 ? (starts.at(-1)! - starts[0]!) / (starts.length - 1) : 900;
  const era = currency.seededCount / currency.eraLength;
  if (!Number.isFinite(starterFraction) || starterFraction < 0 || starterFraction > 1)
    throw new Error("starter fraction must be between zero and one");
  const nonAdvance = options.nonAdvanceComputeUnits ?? Array(FIXED_TXS_PER_CLAIM).fill(1_400_000);
  if (nonAdvance.length !== FIXED_TXS_PER_CLAIM || nonAdvance.some((u) => !Number.isSafeInteger(u) || u < 1 || u > 1_400_000))
    throw new Error("non-advance profile must cover every fixed transaction");
  let price = reader.network === "devnet" || !options.priceSource ? null : await options.priceSource();
  if (price && (ms - price.asOfMs > 900_000 || price.asOfMs > ms || price.lamportsPerWholeToken <= 0n)) price = null;
  return {
    version: 1, network: reader.network, mode: options.mode,
    txs: estimateTxsPerClaim(options.mode), signaturesPerTx: 1, lamportsPerSignature,
    priority: { p75MicroLamports: p75, capMicroLamports: options.capMicroLamports, effectiveMicroLamports: effective,
      capped: p75 > options.capMicroLamports, sampledAtMs: cache.get("priority")!.until - 60_000 },
    cu: { advance: NATIVE_PROOF_STEP_COMPUTE_UNITS, nonAdvance, extraTx: 1_400_000,
      source: options.nonAdvanceComputeUnits ? "journal" : "upper-bound" },
    rent: { refundablePerClaimLamports: commitment + verification + claim, parts: { commitment, verification, claim },
      holdSeconds: options.workWindow + options.proofWindow - options.sequentialWorkSeconds - options.seedFinalitySeconds + 30,
      ataOneOffLamports: ataExists ? 0n : tokenAccount },
    reward: { nextEpochBudget: era < LAST_ERA ? currency.epochBudget >> era : 0n, era, decimals: currency.decimals,
      symbol: currency.symbol, meanClaimants, claimantsSource: finished.length ? "trailing" : "none",
      epochsPerDay: Math.min(EVERY_EPOCH_GRID, 86_400 / Math.max(900, gap)) },
    price,
    starterFraction,
  };
}
