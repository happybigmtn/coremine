import { test } from "node:test";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { leBigInt, planAdvance } from "../client/advance-planner.js";
import { NATIVE_PROOF_STEPS } from "../client/native-constants.js";
import {
  CADENCE_SOURCES, CHAIN_DAY_SECONDS, U64_MAX, applySettingChange, nextRevision, parseRevision, parseSignedClaimsPerDay, cadencePhase, chainDayStart, claimsUsedInChainDay, estimateTxsPerClaim,
  initialCadenceState, nextChainDayBoundary, normalizeClaimsPerDay, quoteCadence, quoteCadenceOptions, recordWorked,
  shouldWork, type CadenceState, type ClaimCostInputsV1, type ClaimsPerDay,
} from "../client/claim-cost.js";

const inputs = (over: Partial<ClaimCostInputsV1> = {}, mode: "legacy" | "batched" = "legacy"): ClaimCostInputsV1 => ({
  version: 1, network: "devnet", mode, txs: estimateTxsPerClaim(mode), signaturesPerTx: 1, lamportsPerSignature: 5_000n,
  priority: { p75MicroLamports: 0n, capMicroLamports: 0n, effectiveMicroLamports: 0n, capped: false, sampledAtMs: 0 },
  cu: { advance: 1_300_000, nonAdvance: Array(10).fill(1_400_000), extraTx: 1_400_000, source: "upper-bound" },
  rent: { refundablePerClaimLamports: 15_036_800n, parts: { commitment: 1_300_480n, verification: 12_232_640n, claim: 1_503_680n },
    holdSeconds: 2_580, ataOneOffLamports: 0n },
  reward: { nextEpochBudget: 1_000_000_000n, era: 0n, decimals: 6, symbol: "CMR3", meanClaimants: 8, claimantsSource: "trailing", epochsPerDay: 96 },
  price: null, starterFraction: 0, ...over,
});
const schedule = { now: 1_800_000_000n, phase: 12_345n };

test("setting accepts every network's values and normalizes 96", () => {
  assert.equal(normalizeClaimsPerDay("96"), "every_epoch");
  assert.equal(normalizeClaimsPerDay("paused"), "paused");
  assert.equal(normalizeClaimsPerDay("24"), 24);
  assert.deepEqual(CADENCE_SOURCES, ["server", "server-cached", "none", "local"]);
  for (const bad of ["0", "97", "01", "1.5", 0, 97, 1.5, "", null]) assert.throws(() => normalizeClaimsPerDay(bad));
});

test("legacy claim is 66 txs, its advance equals the IDL step count", () => {
  const t = estimateTxsPerClaim("legacy");
  assert.equal(t.advance.mean, NATIVE_PROOF_STEPS);
  assert.deepEqual([t.fixed, t.total.min, t.total.max], [10, 66, 66]);
});

test("batched distribution matches the planner", () => {
  const t = estimateTxsPerClaim("batched");
  let sum = 0, max = 0;
  const samples = 400;
  for (let i = 0; i < samples; i++) {
    const ell = leBigInt(randomBytes(32)) | (1n << 255n) | 3n;
    const n = planAdvance(ell, leBigInt(randomBytes(32)) % ell, "batched").length;
    sum += n; max = Math.max(max, n);
  }
  assert.ok(Math.abs(sum / samples - t.advance.mean) < 0.3, `planner mean ${sum / samples} vs DP ${t.advance.mean}`);
  assert.ok(max <= t.advance.max);
  assert.ok(t.advance.max <= planAdvance((1n << 256n) - 1n, (1n << 256n) - 1n, "batched").length);
});

test("golden devnet quotes (gas only, shareForfeited over measured epochs)", () => {
  const every = quoteCadence(inputs(), "every_epoch", schedule);
  assert.equal(every.lamportsPerClaim.expected, 330_000n);
  assert.equal(every.lamportsPerDay.expected, 31_680_000n);
  assert.equal(every.shareForfeited, 0);
  assert.equal(every.rewardPerClaimBaseUnits, null);
  assert.ok(every.warnings.some((w) => w.code === "UNPRICED"));
  const n24 = quoteCadence(inputs(), 24, schedule);
  assert.equal(n24.lamportsPerDay.expected, 7_920_000n);
  assert.equal(n24.shareForfeited, 0.75);
  const slow = quoteCadence(inputs({ reward: { ...inputs().reward, epochsPerDay: 90 } }), "every_epoch", schedule);
  assert.equal(slow.shareForfeited, 0);
  assert.equal(quoteCadence(inputs(), "paused", schedule).lamportsPerDay.expected, 0n);
  assert.equal(quoteCadenceOptions(inputs(), schedule).length, 9);
});

test("priority cap and mainnet-beta reward warnings are advisory and need a price", () => {
  const capped = inputs({ priority: { p75MicroLamports: 5_000n, capMicroLamports: 1_000n, effectiveMicroLamports: 1_000n, capped: true, sampledAtMs: 0 } });
  const q = quoteCadence(capped, 24, schedule);
  assert.ok(q.warnings.some((w) => w.code === "PRIORITY_CAPPED"));
  assert.equal(q.lamportsPerClaim.expected, 330_000n + 56n * 1_300n + 10n * 1_400n);
  const mainnet = inputs({ network: "mainnet-beta" });
  const unpriced = quoteCadence(mainnet, 24, schedule);
  assert.equal(unpriced.rewardPerClaimBaseUnits, 125_000_000n);
  assert.ok(unpriced.warnings.some((w) => w.code === "UNPRICED"));
  assert.ok(!unpriced.warnings.some((w) => w.code.startsWith("REWARD_BELOW_GAS")));
  // 1 Core = 1,000 lamports: gas 330,000 lamports = 330 Core > 125 Core reward.
  const priced = quoteCadence({ ...mainnet, price: { lamportsPerWholeToken: 1_000n, source: "test", asOfMs: 0 } }, 24, schedule);
  const w = priced.warnings.find((x) => x.code === "REWARD_BELOW_GAS");
  assert.ok(w && w.blocking === false && w.level === "warn");
  assert.equal(priced.gasPerClaimInRewardUnits, 330_000_000n);
});

test("quote exposes chain-day and round boundaries as unix seconds", () => {
  const q = quoteCadence(inputs(), 4, schedule);
  assert.equal(q.nextChainDayBoundary, nextChainDayBoundary(schedule.now, schedule.phase));
  assert.equal(q.roundBoundariesThisChainDay.length, 4);
  assert.equal(q.roundBoundariesThisChainDay[0], chainDayStart(schedule.now, schedule.phase));
  assert.ok(q.nextRoundBoundary > schedule.now && q.nextRoundBoundary <= q.nextChainDayBoundary);
  assert.equal((q.nextChainDayBoundary - schedule.phase) % CHAIN_DAY_SECONDS, 0n);
});

// A synthetic chain: epochs start back to back with gaps of 900..960 s.
function simulate(days: number, seed: number, changes: Array<{ at: bigint; setting: ClaimsPerDay; phase?: bigint }>,
  first: ClaimsPerDay, phase: bigint) {
  let x = seed;
  const rand = () => ((x = (x * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);
  let state: CadenceState = initialCadenceState(first, phase);
  const worked: bigint[] = [];
  const t0 = 1_800_000_000n;
  let t = t0, pending = [...changes];
  while (t < t0 + BigInt(days) * CHAIN_DAY_SECONDS) {
    while (pending.length && pending[0]!.at <= t) {
      const c = pending.shift()!;
      state = applySettingChange(state, c.setting, c.phase ?? state.phase, c.at);
      worked.push(-c.at); // marker
    }
    if (shouldWork(state, t)) { state = recordWorked(state, t); worked.push(t); }
    t += 900n + BigInt(Math.floor(rand() * 61));
  }
  return { worked: worked.filter((w) => w > 0n), state };
}
const perDay = (worked: bigint[], phase: bigint) => {
  const m = new Map<bigint, number>();
  for (const w of worked) { const d = chainDayStart(w, phase); m.set(d, (m.get(d) ?? 0) + 1); }
  return m;
};

test("N per chain day, deterministic", () => {
  for (const n of [1, 2, 4, 7, 24, 48, 95]) {
    const a = simulate(4, 7, [], n, 3_333n), b = simulate(4, 7, [], n, 3_333n);
    assert.deepEqual(a.worked, b.worked);
    for (const [, count] of perDay(a.worked, 3_333n)) assert.ok(count <= n, `N=${n} got ${count}`);
  }
  assert.notEqual(cadencePhase("g", "c", "r1"), cadencePhase("g", "c", "r2"));
});

for (const [from, to] of [[4, 24], [24, 4], [1, 95], [48, 2]] as const) {
  test(`N change ${from} -> ${to}: no claim before the next round, 0 beyond N in the spanning chain day`, () => {
    const phase = 777n, at = 1_800_000_000n + CHAIN_DAY_SECONDS + 40_000n;
    const { worked, state } = simulate(3, 11, [{ at, setting: to }], from, phase);
    const boundary = state.effectiveFrom;
    assert.ok(boundary > at);
    assert.ok(!worked.some((w) => w >= at && w < boundary), "a claim landed before the next round");
    const day = chainDayStart(at, phase);
    const before = worked.filter((w) => w >= day && w < at).length;
    const after = worked.filter((w) => w >= at && w < day + CHAIN_DAY_SECONDS).length;
    assert.ok(after <= Math.max(0, to - before), `extra claims: before ${before} after ${after} N ${to}`);
  });
}

test("phase change: next round on the new grid, 0 extra in the new chain day", () => {
  const at = 1_800_000_000n + 50_000n;
  const { worked, state } = simulate(3, 5, [{ at, setting: 6, phase: 40_000n }], 6, 1_000n);
  assert.ok(!worked.some((w) => w >= at && w < state.effectiveFrom));
  for (const [, count] of perDay(worked.filter((w) => w >= at), 40_000n)) assert.ok(count <= 6);
  const day = chainDayStart(at, 40_000n);
  assert.ok(claimsUsedInChainDay(state, day) <= 6);
  for (const [, count] of perDay(worked, 40_000n)) assert.ok(count <= 6, `new-grid chain day has ${count}`);
});

test("pause stops new work at once; record revisions apply monotonically", () => {
  let s = initialCadenceState(24, 0n);
  assert.equal(s.revision, null);
  s = applySettingChange(s, "paused", 0n, 100n, 3n);
  assert.equal(shouldWork(s, 200n), false);
  assert.equal(s.revision, 3n);
  assert.equal(applySettingChange(s, 24, 0n, 300n, 3n), s, "an equal revision is ignored");
  assert.equal(applySettingChange(s, 24, 0n, 300n, 2n), s, "a lower revision is ignored");
  const next = applySettingChange(s, 24, 0n, 300n, 4n);
  assert.equal(next.revision, 4n);
  assert.equal(next.setting, 24);
});

test("signed text refuses 96; revisions are checked u64 bigints (N-c, N-d)", () => {
  assert.equal(normalizeClaimsPerDay("96"), "every_epoch"); // UI / local only
  assert.equal(parseSignedClaimsPerDay("every_epoch"), "every_epoch");
  assert.equal(parseSignedClaimsPerDay("paused"), "paused");
  assert.equal(parseSignedClaimsPerDay("95"), 95);
  for (const bad of ["96", "0", "01", "97", "1.5", " 24", "EVERY_EPOCH"]) assert.throws(() => parseSignedClaimsPerDay(bad), bad);
  assert.equal(parseRevision("0"), 0n);
  assert.equal(parseRevision("18446744073709551615"), U64_MAX);
  assert.equal(parseRevision("9007199254740993"), 9007199254740993n); // > 2^53, exact as bigint
  for (const bad of ["18446744073709551616", "01", "-1", "1e3", ""]) assert.throws(() => parseRevision(bad), bad);
  assert.equal(nextRevision(9007199254740992n), 9007199254740993n);
  assert.throws(() => nextRevision(U64_MAX));
  assert.throws(() => applySettingChange(initialCadenceState("every_epoch", 0n), 24, 0n, 0n, U64_MAX + 1n));
});
