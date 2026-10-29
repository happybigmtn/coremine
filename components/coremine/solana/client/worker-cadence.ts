import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { applySettingChange, cadenceDisplay, cadencePhase, claimsUsedInChainDay, decodeCadenceState,
  encodeCadenceState, helperAllowsEpoch, initialCadenceState, nextChainDayBoundary, nextDueTime, nextSlotBoundary,
  parseCadence, parseRevision, recordWorked, shouldWork, slotOf, slotStart, chainDayStart, EVERY_EPOCH_GRID,
  type CadenceConfig, type StoredCadenceState, type HelperTerms, type CadenceSource } from "./cadence.js";

export interface CadenceWorkerState {
  cadence?: StoredCadenceState;
  cadenceSource?: CadenceSource;
  recordSequence?: string | null;
  lastWorkedEpoch?: string;
}
export interface CadenceCandidate { now: bigint; start: bigint; proofDeadline: bigint; commitDeadline?: bigint; helper: HelperTerms | null }
export const MAINNET_BETA_GENESIS = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
export interface WorkerCadenceOptions {
  genesis: string; currency: string; recipient: string; stateRoot: string; config?: CadenceConfig;
  state: CadenceWorkerState; save(): Promise<void>; selfPaying: boolean;
  candidate(start?: bigint): Promise<CadenceCandidate>;
  server?: { read(): Promise<{ config: CadenceConfig; source: CadenceSource; revision: string | null }> };
}
/** Admission policy shared by the loop's directory gate and the selection race check. */
export class WorkerCadence {
  private setting: CadenceConfig;
  private hasOverride = false;
  private now = 0n;
  private waitUntil: bigint | null = null;
  private revision?: bigint;
  constructor(private readonly options: WorkerCadenceOptions) { this.setting = options.config ?? parseCadence(); }
  get enabled() { return this.options.config !== undefined || this.hasOverride || !!this.options.server || !!this.options.state.cadence; }
  private phase(config: CadenceConfig) {
    return config.phaseSeconds === "auto" ? cadencePhase(this.options.genesis, this.options.currency, this.options.recipient) : config.phaseSeconds;
  }
  private current() {
    return this.options.state.cadence ? decodeCadenceState(this.options.state.cadence)
      : initialCadenceState(this.setting.claimsPerDay, this.phase(this.setting));
  }
  private async refresh() {
    this.revision = undefined;
    if (this.options.genesis === MAINNET_BETA_GENESIS) {
      this.setting = parseCadence();
      this.hasOverride = false;
      this.options.state.cadenceSource = "local";
      process.stderr.write(`${JSON.stringify({ cadence_refused: { reason: "cluster_blocked" } })}\n`);
      return;
    }
    if (this.options.server) {
      const record = await this.options.server.read();
      // The worker state supplies a second durable high-water mark, even if the cache is lost.
      if (record.revision && this.options.state.recordSequence
        && parseRevision(record.revision) < parseRevision(this.options.state.recordSequence)) {
        this.options.state.cadenceSource = "server-cached";
        const retained = this.current();
        this.setting = { claimsPerDay: retained.setting, phaseSeconds: retained.phase };
        return;
      }
      this.setting = record.config;
      this.options.state.cadenceSource = record.source;
      if (record.revision) {
        this.revision = parseRevision(record.revision);
        this.options.state.recordSequence = record.revision;
      }
      return;
    }
    try {
      this.setting = parseCadence(JSON.parse(await readFile(join(this.options.stateRoot, "cadence-v1.json"), "utf8")));
      this.hasOverride = true;
    } catch (error) {
      if (!(error instanceof Error && "code" in error && error.code === "ENOENT")) throw error;
      this.hasOverride = false;
      this.setting = this.options.config ?? parseCadence();
    }
    if (this.enabled) this.options.state.cadenceSource = "local";
  }
  async allows(start?: bigint): Promise<boolean> {
    await this.refresh();
    // Pause is effective immediately and requires no chain read, including when it changes live.
    if (this.setting.claimsPerDay === "paused") {
      const old = this.current();
      const state = applySettingChange(old, "paused", this.phase(this.setting), this.now, this.revision);
      this.options.state.cadence = encodeCadenceState(state);
      this.waitUntil = null;
      await this.options.save();
      return false;
    }
    const current = this.current();
    const untouchedDefault = !this.options.config && !this.hasOverride && !this.options.server
      && current.setting === "every_epoch" && current.effectiveFrom === 0n;
    if (untouchedDefault && this.options.selfPaying) return true;
    const candidate = await this.options.candidate(start);
    this.now = candidate.now;
    const state = applySettingChange(this.current(), this.setting.claimsPerDay, this.phase(this.setting), candidate.now, this.revision);
    this.options.state.cadence = encodeCadenceState(state);
    await this.options.save();
    const grid = typeof state.setting === "number" ? state.setting : EVERY_EPOCH_GRID;
    const nextRound = nextSlotBoundary(candidate.now, grid, state.phase);
    const boundaries = [nextDueTime(state, candidate.now), candidate.commitDeadline]
      .filter((time): time is bigint => typeof time === "bigint" && time > candidate.now);
    this.waitUntil = boundaries.reduce((first, time) => time < first ? time : first, nextRound);
    return shouldWork(state, candidate.start)
      && (this.options.selfPaying || helperAllowsEpoch(candidate.helper, candidate.proofDeadline));
  }
  /** Called after the selection journal is saved, before NativeMiningClient opens or ticks. */
  async selected(start: bigint, epoch: string): Promise<void> {
    const state = recordWorked(this.current(), start);
    if (start > this.now) this.now = start;
    this.options.state.cadence = encodeCadenceState(state);
    if (state.lastWorkedStart === start) this.options.state.lastWorkedEpoch = epoch;
    await this.options.save();
  }
  async snapshot(now: bigint) {
    await this.refresh();
    this.options.state.cadence = encodeCadenceState(applySettingChange(this.current(),
      this.setting.claimsPerDay, this.phase(this.setting), now, this.revision));
    return this.status(now);
  }
  status(now = this.now) {
    const state = this.current();
    const grid = typeof state.setting === "number" ? state.setting : EVERY_EPOCH_GRID;
    const first = slotOf(chainDayStart(now, state.phase), grid, state.phase);
    return { claimsPerDay: state.setting, phase: String(state.phase), cadenceSource: this.options.state.cadenceSource ?? "local",
      revision: state.revision === null ? null : String(state.revision), recordSequence: this.options.state.recordSequence ?? null,
      effectiveFrom: String(state.effectiveFrom), lastWorkedEpoch: this.options.state.lastWorkedEpoch ?? null,
      lastWorkedStart: state.lastWorkedStart === null ? null : String(state.lastWorkedStart),
      claimsUsedThisChainDay: claimsUsedInChainDay(state, now), nextChainDayBoundary: String(nextChainDayBoundary(now, state.phase)),
      nextRoundBoundary: String(nextSlotBoundary(now, grid, state.phase)),
      roundBoundariesThisChainDay: Array.from({ length: grid }, (_, i) => String(slotStart(first + BigInt(i), grid, state.phase))),
      ...cadenceDisplay(state, now) };
  }
  sleepMilliseconds(poll: number): number {
    if (this.waitUntil === null || this.waitUntil <= this.now) return poll;
    return Math.min(10 * poll, Number(this.waitUntil - this.now) * 1000);
  }
}

/** A refused directory gate leaves both the counter and the active list untouched. */
export async function openWorkerJourney(state: { next: number; active: string[] },
  allows: () => Promise<boolean>, save: () => Promise<void>): Promise<boolean> {
  if (!await allows()) return false;
  state.active.push(state.next.toString().padStart(4, "0"));
  state.next++;
  await save();
  return true;
}

/** One finite loop round. Admission controls new journeys; held clients always get their tick. */
export async function* runWorkerCadenceRound(state: { next: number; active: string[] }, options: {
  openNew: boolean; allows(): Promise<boolean>; save(): Promise<void>;
  step(name: string): Promise<string | undefined>; stopped(): boolean;
  admissionError?(thrown: unknown): void;
}) {
  if (options.openNew) {
    let allowed = false;
    try { allowed = await options.allows(); }
    catch (thrown) {
      if (!options.admissionError) throw thrown;
      options.admissionError(thrown);
    }
    if (allowed) await openWorkerJourney(state, async () => true, options.save);
  }
  yield { kind: "admission" } as const;
  for (const name of [...state.active]) {
    if (options.stopped()) break;
    yield { kind: "step", name, observed: await options.step(name) } as const;
  }
}
