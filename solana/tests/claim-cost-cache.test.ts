import test from "node:test";
import assert from "node:assert/strict";
import { loadClaimCostInputs, quoteCadence, type ClaimCostReader } from "../client/claim-cost.js";

function fixture() {
  const calls = new Map<string, number>();
  const read = <T>(key: string, value: T) => { calls.set(key, (calls.get(key) ?? 0) + 1); return Promise.resolve(value); };
  let now = 10_000n, latest = 3n, exists = false;
  const reader: ClaimCostReader = {
    network: "mainnet-beta", nowSeconds: () => Promise.resolve(now), lamportsPerSignature: () => read("fee", 5_000n),
    recentPrioritizationFees: () => read("priority", [0n, 1_000n, 4_000n, 5_000n]),
    accountSizes: () => ({ commitment: 1, verification: 2, claim: 3, tokenAccount: 4 }),
    rentExempt: (size) => read(`rent:${size}`, BigInt(size) * 100n),
    recipientTokenAccountExists: () => read("ata", exists),
    currency: () => read("currency", { epochBudget: 1_000_000_000n, eraLength: 3500n, seededCount: 3500n,
      latestEpoch: latest, decimals: 6, symbol: "CORE" }),
    epoch: (number) => read(`epoch:${number}`, { number, count: 3n, startTime: number * 1_000n,
      proofDeadline: number === latest ? 10_001n : 9_999n, minedByUs: number === 1n }),
    starterFraction: () => Promise.resolve(0.5),
  };
  return { reader, calls, setNow: (value: bigint) => { now = value; }, setLatest: (value: bigint) => { latest = value; },
    setExists: (value: boolean) => { exists = value; } };
}
const options = { mode: "legacy", capMicroLamports: 1_000n, workWindow: 900, proofWindow: 1800,
  sequentialWorkSeconds: 120, seedFinalitySeconds: 30 } as const;

test("cost reads cache fees, priority, currency and rent with separate TTLs", async () => {
  const f = fixture();
  await loadClaimCostInputs(f.reader, { ...options, nowMs: 0 });
  const second = await loadClaimCostInputs(f.reader, { ...options, nowMs: 59_999 });
  assert.equal(f.calls.get("fee"), 1); assert.equal(f.calls.get("priority"), 1);
  assert.equal(f.calls.get("currency"), 1); assert.equal(f.calls.get("rent:1"), 1);
  assert.equal(second.priority.sampledAtMs, 0);
  assert.equal(f.calls.get("epoch:2"), 1); // closed epochs never change
  assert.equal(f.calls.get("epoch:3"), 2); // live counts must not be frozen
  await loadClaimCostInputs(f.reader, { ...options, nowMs: 60_000 });
  assert.equal(f.calls.get("priority"), 2);
  await loadClaimCostInputs(f.reader, { ...options, nowMs: 300_000 });
  assert.equal(f.calls.get("currency"), 2); assert.equal(f.calls.get("fee"), 1);
  await loadClaimCostInputs(f.reader, { ...options, nowMs: 3_600_000 });
  assert.equal(f.calls.get("fee"), 2); assert.equal(f.calls.get("rent:1"), 1);
  await loadClaimCostInputs(f.reader, { ...options, nowMs: 86_400_000 });
  assert.equal(f.calls.get("rent:1"), 2);
});

test("epoch hints invalidate currency, closed epochs add our missing claim, ATA cache lasts until found", async () => {
  const f = fixture();
  const first = await loadClaimCostInputs(f.reader, { ...options, nowMs: 0, latestEpoch: 3n });
  assert.equal(first.reward.nextEpochBudget, 500_000_000n);
  assert.equal(first.reward.meanClaimants, 3.5); // count 3 + one hypothetical entrant, except our epoch
  assert.equal(first.reward.epochsPerDay, 86.4);
  assert.equal(first.rent.ataOneOffLamports, 400n);
  f.setLatest(4n); f.setNow(10_002n); f.setExists(true);
  const next = await loadClaimCostInputs(f.reader, { ...options, nowMs: 1, latestEpoch: 4n });
  assert.equal(f.calls.get("currency"), 2);
  assert.equal(next.rent.ataOneOffLamports, 0n);
  await loadClaimCostInputs(f.reader, { ...options, nowMs: 2, latestEpoch: 4n });
  assert.equal(f.calls.get("ata"), 2);
  assert.equal(f.calls.get("epoch:3"), 2);
  assert.equal(next.rent.holdSeconds, 2_580);
});

test("stale, future and nonpositive prices are unpriced and never generate reward warnings", async () => {
  const f = fixture();
  for (const price of [
    { lamportsPerWholeToken: 1_000n, asOfMs: 0, source: "test" },
    { lamportsPerWholeToken: 1_000n, asOfMs: 900_002, source: "test" },
    { lamportsPerWholeToken: 0n, asOfMs: 900_001, source: "test" },
  ]) {
    const inputs = await loadClaimCostInputs(f.reader, { ...options, nowMs: 900_001, priceSource: async () => price });
    assert.equal(inputs.price, null);
    assert.ok(!quoteCadence(inputs, 24, { now: 10_000n, phase: 0n }).warnings.some((w) => w.code.startsWith("REWARD")));
  }
});

test("priority cap, starter, ATA, fallback and simultaneous rent remain separate", async () => {
  const f = fixture();
  const inputs = await loadClaimCostInputs(f.reader, { ...options, nowMs: 1000 });
  const quote = quoteCadence(inputs, "every_epoch", { now: 10_000n, phase: 0n });
  assert.equal(quote.lamportsPerClaim.expected, 67n * 5000n + 56n * 1300n + 11n * 1400n);
  assert.equal(quote.lamportsPerClaim.worst, 70n * 5000n + 56n * 1300n + 14n * 1400n);
  assert.equal(quote.oneOffLamports, 400n); assert.equal(quote.peakRentHeldLamports, 1800n);
  assert.ok(quote.warnings.some((w) => w.code === "PRIORITY_CAPPED"));
  assert.equal(quote.shareForfeited, 0);
});

test("lamports and rewards above Number's exact integer range retain every base unit", async () => {
  const f = fixture();
  const base = await loadClaimCostInputs(f.reader, { ...options, nowMs: 0 });
  const fee = (1n << 63n) + 1n, budget = (1n << 64n) - 1n;
  const inputs = { ...base, lamportsPerSignature: fee, starterFraction: 0,
    price: { lamportsPerWholeToken: 1_000n, asOfMs: 0, source: "fixture" },
    priority: { ...base.priority, effectiveMicroLamports: 0n, capMicroLamports: 0n },
    reward: { ...base.reward, nextEpochBudget: budget, meanClaimants: 1, epochsPerDay: 96 } };
  const quote = quoteCadence(inputs, 24, { now: 10_000n, phase: 0n });
  assert.equal(quote.lamportsPerClaim.expected, 66n * fee);
  assert.equal(quote.lamportsPerDay.expected, 24n * 66n * fee);
  assert.equal(quote.rewardPerClaimBaseUnits, budget);
  assert.equal(quote.rewardPerDayBaseUnits, 24n * budget);
});

test("priced reward warnings cover the cap and empty emission without blocking", async () => {
  const f = fixture();
  const base = await loadClaimCostInputs(f.reader, { ...options, nowMs: 0 });
  const priced = { ...base, starterFraction: 0,
    priority: { ...base.priority, effectiveMicroLamports: 0n, capMicroLamports: 1000n },
    price: { lamportsPerWholeToken: 1_000n, asOfMs: 0, source: "fixture" },
    reward: { ...base.reward, nextEpochBudget: 400_000_000n, meanClaimants: 1 } };
  const q = quoteCadence(priced, 24, { now: 10_000n, phase: 0n });
  assert.ok(q.warnings.some((w) => w.code === "REWARD_BELOW_GAS_AT_CAP"));
  const none = quoteCadence({ ...priced, reward: { ...priced.reward, nextEpochBudget: 0n, claimantsSource: "none" } },
    24, { now: 10_000n, phase: 0n });
  assert.ok(none.warnings.some((w) => w.code === "NO_REWARD"));
  assert.ok(none.warnings.some((w) => w.code === "CLAIMANTS_UNKNOWN"));
  assert.ok([...q.warnings, ...none.warnings].every((w) => !w.blocking));
});
