import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readdir, rm, writeFile, mkdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { applySettingChange, cadenceDisplay, cadencePhase, chainDayStart, decodeCadenceState,
  encodeCadenceState, initialCadenceState, nextDueTime, parseCadence, recordWorked, shouldWork, slotOf,
  type HelperTerms } from "../client/cadence.js";
import { estimateTxsPerClaim, quoteCadence, type ClaimCostInputsV1 } from "../client/claim-cost.js";
import { openWorkerJourney, runWorkerCadenceRound, WorkerCadence, type CadenceWorkerState } from "../client/worker-cadence.js";

const gasInputs = (): ClaimCostInputsV1 => ({
  version: 1, network: "mainnet-beta", mode: "legacy", txs: estimateTxsPerClaim("legacy"), signaturesPerTx: 1, lamportsPerSignature: 5_000n,
  priority: { p75MicroLamports: 0n, capMicroLamports: 0n, effectiveMicroLamports: 0n, capped: false, sampledAtMs: 0 },
  cu: { advance: 1_300_000, nonAdvance: Array(10).fill(1_400_000), extraTx: 1_400_000, source: "upper-bound" },
  rent: { refundablePerClaimLamports: 15_036_800n, parts: { commitment: 1_300_480n, verification: 12_232_640n, claim: 1_503_680n },
    holdSeconds: 2_580, ataOneOffLamports: 0n },
  reward: { nextEpochBudget: 0n, era: 76n, decimals: 6, symbol: "CORE", meanClaimants: 1, claimantsSource: "none", epochsPerDay: 96 },
  price: null, starterFraction: 0,
});

test("cadence slot grid follows epoch start_time", () => {
  const old = process.env.TZ;
  const run = (tz: string) => {
    process.env.TZ = tz;
    let state = initialCadenceState(7, 3_333n);
    for (let start = 1_793_145_600n; start < 1_793_145_600n + 4n * 86_400n; start += 913n)
      if (shouldWork(state, start)) state = recordWorked(state, start);
    return state.workedStarts;
  };
  try { assert.deepEqual(run("UTC"), run("America/New_York")); }
  finally { if (old === undefined) delete process.env.TZ; else process.env.TZ = old; }
  assert.equal(slotOf(86_400n + 3_333n, 7, 3_333n), 7n);
});

test("cadence display converts reset times to local time", () => {
  const state = initialCadenceState(4, 0n), now = 1_793_145_600n;
  const utc = cadenceDisplay(state, now, "UTC"), ny = cadenceDisplay(state, now, "America/New_York");
  assert.notEqual(utc.nextChainDayBoundaryLocal, ny.nextChainDayBoundaryLocal);
  assert.equal(chainDayStart(now, state.phase), 1_793_145_600n);
});

test("local cadence scheduling remains unchanged outside mainnet-beta", async () => {
  const directory = await mkdtemp(join(tmpdir(), "cadence-clusters-"));
  try {
    const results: boolean[][] = [];
    for (const genesis of ["EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG", "local-genesis", "test-genesis"]) {
      let now = 21_600n;
      const worker = new WorkerCadence({ genesis, currency: "currency", recipient: "recipient", stateRoot: directory,
        config: parseCadence({ claimsPerDay: "4", phaseSeconds: "0" }), state: {}, selfPaying: true, save: async () => {},
        candidate: async (start) => ({ now, start: start ?? now, proofDeadline: now + 2_700n, helper: null }) });
      const first = await worker.allows();
      if (first) await worker.selected(now, "epoch-1");
      now = 22_500n;
      const sameRound = await worker.allows();
      now = 43_200n;
      const nextRound = await worker.allows();
      results.push([first, sameRound, nextRound]);
    }
    assert.deepEqual(results, Array.from({ length: 3 }, () => [true, false, true]));
  } finally { await rm(directory, { recursive: true, force: true }); }
  assert.equal(parseCadence({ claimsPerDay: "96" }).claimsPerDay, "every_epoch");
  assert.deepEqual(parseCadence(), { claimsPerDay: "every_epoch", phaseSeconds: "auto" });
  for (const bad of ["0", "97", "01", "1.5", "1\n", "", 0, 1.5]) assert.throws(() => parseCadence({ claimsPerDay: bad }));
  for (const phase of ["86400", "-1", "01", 0]) assert.throws(() => parseCadence({ phaseSeconds: phase }));
  assert.notEqual(cadencePhase("a", "b", "recipient-1"), cadencePhase("a", "b", "recipient-2"));
});

test("mainnet-beta genesis forces every_epoch without reading local or server schedules", async () => {
  const directory = await mkdtemp(join(tmpdir(), "cadence-mainnet-controller-"));
  const genesis = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
  try {
    const fresh: CadenceWorkerState = {};
    const withoutApi = new WorkerCadence({ genesis, currency: "currency", recipient: "recipient", stateRoot: directory,
      config: parseCadence({ claimsPerDay: "paused", phaseSeconds: "0" }), state: fresh, selfPaying: true, save: async () => {},
      candidate: async () => ({ now: 21_600n, start: 21_600n, proofDeadline: 24_300n, helper: null }) });
    assert.equal(await withoutApi.allows(), true);
    assert.equal(decodeCadenceState(fresh.cadence).setting, "every_epoch");

    await writeFile(join(directory, "cadence-v1.json"), JSON.stringify({ claimsPerDay: "paused", phaseSeconds: "0" }));
    const previous = recordWorked(initialCadenceState(4, 0n), 21_600n);
    previous.revision = 8n;
    const persisted: CadenceWorkerState = { cadence: encodeCadenceState(previous), cadenceSource: "server-cached", recordSequence: "9" };
    let serverReads = 0, now = 259_200n;
    const withApi = new WorkerCadence({ genesis, currency: "currency", recipient: "recipient", stateRoot: directory,
      config: parseCadence({ claimsPerDay: "1", phaseSeconds: "0" }), state: persisted, selfPaying: false, save: async () => {},
      server: { read: async () => { serverReads++; throw new Error("blocked mainnet server read"); } },
      candidate: async () => ({ now, start: now, proofDeadline: now + 2_700n,
        helper: { used: 9n, maxClaims: 10n, expires: now + 2_700n } }) });
    assert.equal(await withApi.allows(), false);
    now = 260_000n;
    assert.equal(await withApi.allows(), true);
    assert.equal(serverReads, 0);
    const state = decodeCadenceState(persisted.cadence);
    assert.equal(state.setting, "every_epoch");
    assert.equal(state.revision, 8n);
    assert.equal(persisted.recordSequence, "9");
    assert.deepEqual(state.workedStarts, [21_600n]);
    assert.equal(persisted.cadenceSource, "local");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("raised N applies from the next round with no immediate extra claim", () => {
  const before = recordWorked(initialCadenceState(4, 0n), 21_600n);
  const changed = applySettingChange(before, 24, 0n, 23_000n);
  assert.deepEqual(changed.workedStarts, before.workedStarts);
  for (let t = 23_000n; t < changed.effectiveFrom; t++) assert.equal(shouldWork(changed, t), false);
  assert.equal(changed.effectiveFrom, 25_200n);
  assert.equal(shouldWork(changed, changed.effectiveFrom), true);
  assert.equal(shouldWork(before, changed.effectiveFrom), false);
  assert.deepEqual(decodeCadenceState(encodeCadenceState(changed)), changed);
  assert.equal(nextDueTime(changed, 23_000n), 25_200n);
});

test("quote without price is gas only", () => {
  const quote = quoteCadence(gasInputs(), 24, { now: 1_800_000_000n, phase: 0n });
  assert.equal(quote.lamportsPerClaim.expected, 330_000n);
  assert.equal(quote.gasPerClaimInRewardUnits, null);
  assert.equal(quote.gasPerDayInRewardUnits, null);
  assert.equal(quote.rewardPerClaimBaseUnits, null);
  assert.equal(quote.rewardPerDayBaseUnits, null);
  assert.deepEqual(quote.warnings.map((w) => w.code), ["UNPRICED"]);
  assert.ok(quote.warnings.every((w) => !w.blocking));
});

async function gateFixture(claimsPerDay: string, terms: HelperTerms | null = { used: 0n, maxClaims: 100n, expires: 200_000n },
  selfPaying = false) {
  const directory = await mkdtemp(join(tmpdir(), "cadence-ruling-"));
  const state: CadenceWorkerState & { next: number; active: string[] } = { next: 1, active: [] };
  let reads = 0, saved = 0;
  const cadence = new WorkerCadence({ genesis: "non-devnet", currency: "currency", recipient: "recipient", stateRoot: directory,
    config: parseCadence({ claimsPerDay, phaseSeconds: "0" }), state, save: async () => { saved++; }, selfPaying,
    candidate: async (start) => { reads++; return { now: 86_400n, start: start ?? 86_400n, proofDeadline: 89_100n, helper: terms }; } });
  const open = () => openWorkerJourney(state, () => cadence.allows(), async () => { saved++; });
  return { directory, state, cadence, open, reads: () => reads, saved: () => saved };
}

test("pause finishes the committed claim and opens no new journey", async () => {
  const fixture = await gateFixture("every_epoch");
  try {
    assert.equal(await fixture.open(), true);
    await fixture.cadence.selected(86_400n, "committed-epoch");
    await writeFile(join(fixture.directory, "cadence-v1.json"), JSON.stringify({ claimsPerDay: "paused" }));
    await mkdir(join(fixture.directory, "journeys", "0001"), { recursive: true });
    const events: string[] = [];
    let spawns = 0, sends = 0;
    const held = ["collect", "cleanup"];
    const round = async () => {
      const results = [];
      for await (const event of runWorkerCadenceRound(fixture.state, { openNew: true, allows: () => fixture.cadence.allows(),
      save: async () => {}, stopped: () => false, step: async (name) => {
        if (name !== "0001") {
          spawns++; sends++;
          await mkdir(join(fixture.directory, "journeys", name));
          return "committed";
        }
        const action = held.shift(); assert.ok(action, "the committed journey receives each remaining tick");
        events.push(action);
        return action === "cleanup" ? "closed" : "submitted";
      } })) if (event.kind === "step") results.push(event);
      return results;
    };
    await round();
    const finished = await round();
    assert.equal(finished[0]?.observed, "closed");
    fixture.state.active = [];
    assert.deepEqual(await round(), []);
    assert.deepEqual(events, ["collect", "cleanup"]);
    assert.equal(spawns, 0); assert.equal(sends, 0);
    assert.deepEqual(fixture.state.active, []); assert.equal(fixture.state.next, 2);
    assert.deepEqual(await readdir(join(fixture.directory, "journeys")), ["0001"]);
    assert.equal(fixture.reads(), 1);
  } finally { await rm(fixture.directory, { recursive: true, force: true }); }
});

test("admission read failure defers new work and continues the active claim", async () => {
  const state = { next: 2, active: ["0001"] };
  const events: string[] = [];
  const errors: string[] = [];
  for await (const event of runWorkerCadenceRound(state, {
    openNew: true,
    allows: async () => { throw new Error("temporary RPC failure"); },
    admissionError: (thrown) => errors.push((thrown as Error).message),
    save: async () => { throw new Error("a deferred admission must not save"); },
    stopped: () => false,
    step: async (name) => { events.push(name); return "collect"; },
  })) if (event.kind === "step") assert.equal(event.observed, "collect");
  assert.deepEqual(events, ["0001"]);
  assert.deepEqual(errors, ["temporary RPC failure"]);
  assert.deepEqual(state, { next: 2, active: ["0001"] });
});

test("skip epoch when helper max_claims is exhausted", async () => {
  const fixture = await gateFixture("4", { used: 2n, maxClaims: 2n, expires: 200_000n });
  try {
    assert.equal(await fixture.open(), false);
    assert.equal(fixture.state.next, 1); assert.deepEqual(fixture.state.active, []);
    assert.deepEqual(await readdir(fixture.directory), []);
    assert.equal(decodeCadenceState(fixture.state.cadence).workedStarts.length, 0);
  } finally { await rm(fixture.directory, { recursive: true, force: true }); }
});

test("skip epoch when helper registration expires before the proof deadline", async () => {
  const fixture = await gateFixture("4", { used: 0n, maxClaims: 10n, expires: 89_099n });
  try {
    assert.equal(await fixture.open(), false); assert.equal(fixture.state.next, 1);
    assert.deepEqual(await readdir(fixture.directory), []);
  } finally { await rm(fixture.directory, { recursive: true, force: true }); }
  const self = await gateFixture("4", { used: 99n, maxClaims: 1n, expires: 0n }, true);
  try { assert.equal(await self.open(), true); }
  finally { await rm(self.directory, { recursive: true, force: true }); }
});

test("helper can use the last claim when expiry reaches the proof deadline", async () => {
  const fixture = await gateFixture("4", { used: 9n, maxClaims: 10n, expires: 89_100n });
  try {
    assert.equal(await fixture.open(), true);
    assert.deepEqual(fixture.state.active, ["0001"]);
  } finally { await rm(fixture.directory, { recursive: true, force: true }); }
});

test("an unregistered helper cannot open a journey", async () => {
  const fixture = await gateFixture("every_epoch", null);
  try {
    assert.equal(await fixture.open(), false);
    assert.equal(fixture.state.next, 1);
    assert.deepEqual(fixture.state.active, []);
    assert.deepEqual(await readdir(fixture.directory), []);
  } finally { await rm(fixture.directory, { recursive: true, force: true }); }
});

test("selection race returns to cadence wait without consuming a round", async () => {
  const fixture = await gateFixture("4");
  try {
    assert.equal(await fixture.cadence.allows(86_400n), true);
    await fixture.cadence.selected(86_400n, "epoch");
    assert.equal(await fixture.cadence.allows(86_401n), false);
    assert.deepEqual(decodeCadenceState(fixture.state.cadence).workedStarts, [86_400n]);
    assert.equal(fixture.state.next, 1);
  } finally { await rm(fixture.directory, { recursive: true, force: true }); }
});

test("default worker records selections without extra chain reads and counts them after a rate change", async () => {
  const directory = await mkdtemp(join(tmpdir(), "cadence-default-history-"));
  const state: CadenceWorkerState = {};
  let reads = 0;
  const worker = new WorkerCadence({ genesis: "any", currency: "currency", recipient: "recipient", stateRoot: directory,
    state, selfPaying: true, save: async () => {}, candidate: async () => {
      reads++; return { now: 130_000n, start: 130_000n, proofDeadline: 132_700n, helper: null };
    } });
  try {
    assert.equal(await worker.allows(), true);
    await worker.selected(86_400n, "epoch-1");
    assert.equal(await worker.allows(), true); assert.equal(reads, 0);
    await worker.selected(87_300n, "epoch-2");
    await writeFile(join(directory, "cadence-v1.json"), JSON.stringify({ claimsPerDay: "1", phaseSeconds: "0" }));
    assert.equal(await worker.allows(), false);
    assert.equal(decodeCadenceState(state.cadence).workedStarts.length, 2);
    assert.equal(worker.status(130_000n).claimsUsedThisChainDay, 2);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("skipped work wakes by the next round or commit deadline within the poll bound", async () => {
  const directory = await mkdtemp(join(tmpdir(), "cadence-wake-"));
  try {
    for (const now of [10_000n, 86_399n]) {
      const worker = new WorkerCadence({ genesis: "any", currency: "currency", recipient: "recipient", stateRoot: directory,
        config: parseCadence({ claimsPerDay: "4", phaseSeconds: "0" }), state: {}, selfPaying: false, save: async () => {},
        candidate: async () => ({ now, start: now, commitDeadline: now === 10_000n ? now + 1n : now + 100n,
          proofDeadline: now + 2_700n, helper: { used: 1n, maxClaims: 1n, expires: now + 3_000n } }) });
      assert.equal(await worker.allows(), false);
      assert.equal(worker.sleepMilliseconds(2000), 1000);
    }
  } finally { await rm(directory, { recursive: true, force: true }); }
});
