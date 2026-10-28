import { createHash } from "node:crypto";

export const CHAIN_DAY_SECONDS = 86_400n;
/** The round grid used for `every_epoch` boundaries: 96 rounds of 900 s. */
export const EVERY_EPOCH_GRID = 96;
export type ClaimsPerDay = "every_epoch" | "paused" | number; // number: integer 1..95

/** UI and local-file input only (N-d): accepts "every_epoch", "paused", an integer 1..96 or its
 * canonical decimal string; 96 is every_epoch. Anything else throws. Valid on every network.
 * Never use this on signed cadence-v1 text; use `parseSignedClaimsPerDay`, which refuses "96". */
export function normalizeClaimsPerDay(value: unknown): ClaimsPerDay {
  if (value === "every_epoch" || value === "paused") return value;
  let n: number | undefined;
  if (typeof value === "number" && Number.isInteger(value)) n = value;
  else if (typeof value === "string" && value.trim() === value && /^[1-9][0-9]?$/.test(value)) n = Number(value);
  if (n === undefined || n < 1 || n > 96) throw new Error(`claimsPerDay must be "every_epoch", "paused" or 1..96, not ${JSON.stringify(value)}`);
  return n === 96 ? "every_epoch" : n;
}

/** The `Claims per day:` value of a signed cadence-v1 message (N-d): exactly "every_epoch",
 * "paused" or canonical 1..95. "96" is refused, so one meaning has one signed spelling. */
export function parseSignedClaimsPerDay(value: string): ClaimsPerDay {
  if (value === "every_epoch" || value === "paused") return value;
  if (/^[1-9][0-9]?$/.test(value) && Number(value) <= 95) return Number(value);
  throw new Error(`signed claimsPerDay must be "every_epoch", "paused" or 1..95, not ${JSON.stringify(value)}`);
}

/** Revisions are u64 (N-c). Kept as bigint; a JS number is never used for a revision. */
export const U64_MAX = (1n << 64n) - 1n;
/** Canonical u64 decimal ("0" or no leading zero, ≤ 2^64−1) → bigint; anything else throws. */
export function parseRevision(value: string): bigint {
  if (!/^(0|[1-9][0-9]{0,19})$/.test(value)) throw new Error(`revision must be a canonical u64 decimal, not ${JSON.stringify(value)}`);
  const r = BigInt(value);
  if (r > U64_MAX) throw new Error(`revision exceeds u64: ${value}`);
  return r;
}
/** Checked `Previous revision + 1` (F2, N-c): throws instead of wrapping at 2^64. */
export function nextRevision(previous: bigint): bigint {
  if (previous < 0n || previous >= U64_MAX) throw new Error(`revision overflow: Previous revision ${previous}`);
  return previous + 1n;
}

const floorDiv = (a: bigint, b: bigint) => (a >= 0n ? a / b : -((-a + b - 1n) / b));
const ceilDiv = (a: bigint, b: bigint) => -floorDiv(-a, b);
const gridOf = (setting: ClaimsPerDay) => (typeof setting === "number" ? setting : EVERY_EPOCH_GRID);

/** The per-recipient chain-day offset: sha256("coremine-cadence-v1" ‖ genesis ‖ currency ‖
 * recipient), first 8 bytes big-endian, mod 86,400. Spreads miners across rounds and fixes
 * where each recipient's chain day starts. */
export function cadencePhase(genesis: string, currency: string, recipient: string): bigint {
  const digest = createHash("sha256").update("coremine-cadence-v1").update(genesis).update(currency)
    .update(recipient).digest();
  return digest.readBigUInt64BE(0) % CHAIN_DAY_SECONDS;
}
/** Slot index of unix time `t` on the N-per-day grid with offset `phase`. */
export const slotOf = (t: bigint, n: number, phase: bigint) => floorDiv((t - phase) * BigInt(n), CHAIN_DAY_SECONDS);
/** First unix second of slot `s`. */
export const slotStart = (s: bigint, n: number, phase: bigint) => phase + ceilDiv(s * CHAIN_DAY_SECONDS, BigInt(n));
/** The next round boundary strictly after `t`. */
export const nextSlotBoundary = (t: bigint, n: number, phase: bigint) => slotStart(slotOf(t, n, phase) + 1n, n, phase);
export const chainDayStart = (t: bigint, phase: bigint) => phase + floorDiv(t - phase, CHAIN_DAY_SECONDS) * CHAIN_DAY_SECONDS;
export const nextChainDayBoundary = (t: bigint, phase: bigint) => chainDayStart(t, phase) + CHAIN_DAY_SECONDS;

/** Where the applied setting came from (Design ruling 16:04; API sketch §7.3). `local` is the
 * worker's own file only (no `cadenceApi`), never browser storage (C7). A voided record (signed by a
 * revoked helper, F5) reads as `none`, never `server-cached`. */
export type CadenceSource = "server" | "server-cached" | "none" | "local";
export const CADENCE_SOURCES: readonly CadenceSource[] = ["server", "server-cached", "none", "local"];

/** Persisted per state root (worker state `cadence`). Times are chain unix seconds (epoch
 * `start_time`), never the miner's wall clock. */
export interface CadenceState {
  setting: ClaimsPerDay;
  phase: bigint;
  /** `revision` of the applied server schedule record (null: none applied, e.g. source `none` or `local`). */
  revision: bigint | null;
  /** The first epoch start at which `setting` may work (the round after the last change). */
  effectiveFrom: bigint;
  lastWorkedStart: bigint | null;
  /** Start times of the epochs selected in the last two chain days (for the per-day cap). */
  workedStarts: bigint[];
}
export function initialCadenceState(setting: ClaimsPerDay, phase: bigint): CadenceState {
  return { setting, phase, revision: null, effectiveFrom: 0n, lastWorkedStart: null, workedStarts: [] };
}
/** A confirmed change at chain time `now`: it applies from the next round of the new grid
 * (no immediate claim); pause applies at once. Unchanged settings are a no-op. With a server
 * record's `revision`, a revision not above the applied one is ignored (monotonic revision). */
export function applySettingChange(state: CadenceState, setting: ClaimsPerDay, phase: bigint, now: bigint,
  revision?: bigint): CadenceState {
  if (revision !== undefined && (revision < 0n || revision > U64_MAX)) throw new Error(`revision outside u64: ${revision}`);
  if (revision !== undefined && state.revision !== null && revision <= state.revision) return state;
  const applied = revision ?? state.revision;
  if (setting === state.setting && phase === state.phase) return { ...state, revision: applied };
  return { ...state, setting, phase, revision: applied,
    effectiveFrom: setting === "paused" ? now : nextSlotBoundary(now, gridOf(setting), phase) };
}
export function claimsUsedInChainDay(state: CadenceState, t: bigint): number {
  const day = chainDayStart(t, state.phase);
  return state.workedStarts.filter((s) => s >= day && s < day + CHAIN_DAY_SECONDS).length;
}
/** Whether the epoch that started at `start` is worked (§1.2). */
export function shouldWork(state: CadenceState, start: bigint): boolean {
  const { setting } = state;
  if (setting === "paused" || start < state.effectiveFrom) return false;
  if (setting === "every_epoch") return true;
  if (state.lastWorkedStart !== null && slotOf(start, setting, state.phase) <= slotOf(state.lastWorkedStart, setting, state.phase))
    return false;
  return claimsUsedInChainDay(state, start) < setting;
}
/** Records a selection (before any commit), pruning starts older than two chain days. */
export function recordWorked(state: CadenceState, start: bigint): CadenceState {
  if (state.workedStarts.includes(start)) return state;
  const last = state.lastWorkedStart !== null && state.lastWorkedStart > start ? state.lastWorkedStart : start;
  const keep = last - 2n * CHAIN_DAY_SECONDS;
  return { ...state, lastWorkedStart: last,
    workedStarts: [...state.workedStarts, start].filter((s) => s >= keep).sort((a, b) => a < b ? -1 : a > b ? 1 : 0) };
}

export interface CadenceConfig { claimsPerDay: ClaimsPerDay; phaseSeconds: "auto" | bigint }
/** Parse a local setting at the config boundary; an omitted block preserves today's worker. */
export function parseCadence(value: unknown = undefined): CadenceConfig {
  if (value === undefined) return { claimsPerDay: "every_epoch", phaseSeconds: "auto" };
  if (typeof value !== "object" || value === null || Array.isArray(value)
    || Object.keys(value).some((key) => !["version", "claimsPerDay", "phaseSeconds"].includes(key)))
    throw new Error("cadence must contain claimsPerDay and optional phaseSeconds");
  if ("version" in value && value.version !== 1) throw new Error("cadence version must be 1");
  const setting = "claimsPerDay" in value ? value.claimsPerDay : "every_epoch";
  const phase = "phaseSeconds" in value ? value.phaseSeconds : "auto";
  if (phase !== "auto" && (typeof phase !== "string" || phase.trim() !== phase || !/^(0|[1-9][0-9]*)$/.test(phase) || BigInt(phase) >= CHAIN_DAY_SECONDS))
    throw new Error('phaseSeconds must be "auto" or a canonical decimal in 0..86399');
  return { claimsPerDay: normalizeClaimsPerDay(setting), phaseSeconds: phase === "auto" ? phase : BigInt(phase) };
}

/** First time a fresh epoch can use the schedule; null means paused. */
export function nextDueTime(state: CadenceState, now: bigint): bigint | null {
  if (state.setting === "paused") return null;
  let due = now > state.effectiveFrom ? now : state.effectiveFrom;
  if (state.setting === "every_epoch") return due;
  if (state.lastWorkedStart !== null && slotOf(due, state.setting, state.phase) <= slotOf(state.lastWorkedStart, state.setting, state.phase))
    due = nextSlotBoundary(state.lastWorkedStart, state.setting, state.phase);
  if (claimsUsedInChainDay(state, due) >= state.setting) due = nextChainDayBoundary(due, state.phase);
  return due;
}

/** Localization is a display operation; none of these strings participates in admission. */
export function cadenceDisplay(state: CadenceState, now: bigint, timeZone?: string) {
  const display = (time: bigint) => new Intl.DateTimeFormat("en-GB", {
    dateStyle: "short", timeStyle: "long", ...(timeZone ? { timeZone } : {}),
  }).format(new Date(Number(time) * 1000));
  return { nextChainDayBoundaryLocal: display(nextChainDayBoundary(now, state.phase)),
    nextRoundBoundaryLocal: display(nextSlotBoundary(now, gridOf(state.setting), state.phase)) };
}

export interface StoredCadenceState {
  setting: ClaimsPerDay; phase: string; revision: string | null; effectiveFrom: string;
  lastWorkedStart: string | null; workedStarts: string[];
}
export function encodeCadenceState(state: CadenceState): StoredCadenceState {
  return { ...state, phase: String(state.phase), revision: state.revision === null ? null : String(state.revision),
    effectiveFrom: String(state.effectiveFrom), lastWorkedStart: state.lastWorkedStart === null ? null : String(state.lastWorkedStart),
    workedStarts: state.workedStarts.map(String) };
}
export function decodeCadenceState(value: unknown): CadenceState {
  if (typeof value !== "object" || value === null || Array.isArray(value)
    || !("setting" in value) || !("phase" in value) || !("effectiveFrom" in value)
    || !("lastWorkedStart" in value) || !("workedStarts" in value)) throw new Error("invalid cadence state");
  const seconds = (v: unknown): bigint => {
    if (typeof v !== "string" || v.trim() !== v || !/^(0|[1-9][0-9]*)$/.test(v)) throw new Error("invalid cadence time");
    return BigInt(v);
  };
  const phase = seconds(value.phase);
  if (phase >= CHAIN_DAY_SECONDS || !Array.isArray(value.workedStarts)) throw new Error("invalid cadence phase or selections");
  const starts = value.workedStarts.map(seconds);
  const last = value.lastWorkedStart === null ? null : seconds(value.lastWorkedStart);
  if (starts.some((s, i) => i > 0 && s <= starts[i - 1]!) || (starts.length > 0 && starts.at(-1) !== last))
    throw new Error("invalid cadence selection order");
  const revision = !("revision" in value) || value.revision === null ? null
    : typeof value.revision === "string" ? parseRevision(value.revision) : (() => { throw new Error("invalid cadence revision"); })();
  return { setting: normalizeClaimsPerDay(value.setting), phase, revision, effectiveFrom: seconds(value.effectiveFrom),
    lastWorkedStart: last, workedStarts: starts };
}

export interface HelperTerms { used: bigint; maxClaims: bigint; expires: bigint }
export function helperAllowsEpoch(terms: HelperTerms | null, proofDeadline: bigint): boolean {
  return terms !== null && terms.used < terms.maxClaims && terms.expires >= proofDeadline;
}
