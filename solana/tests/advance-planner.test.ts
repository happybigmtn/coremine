import { test } from "node:test";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import {
  ADVANCE_PHASE, EXPONENT_BITS, MEASURED_COST_MODEL, PRIMALITY_ROUNDS, PRIME_RANGE,
  advanceModeFromEnv, combinedCost, leBigInt, nextAdvanceStep, planAdvance, primalityCost,
} from "../client/advance-planner.js";
import { NATIVE_PROOF_STEPS, NATIVE_PROOF_STEP_COMPUTE_UNITS } from "../client/native-constants.js";

const ONES = (1n << 256n) - 1n;
const random256 = () => leBigInt(randomBytes(32));
// ℓ is a 256-bit candidate: top bit set, ≡ 3 (mod 4); r = 2^T mod ℓ is below it.
const randomEll = () => random256() | (1n << 255n) | 3n;
const cases: Array<[string, bigint, bigint]> = [
  ["all bits multiply", ONES, ONES],
  ["no residual bits", (1n << 255n) | 3n, 0n],
  ["sparse", (1n << 255n) | 3n, 1n],
  ...Array.from({ length: 200 }, (_, i): [string, bigint, bigint] => {
    const ell = randomEll();
    return [`random ${i}`, ell, random256() % ell];
  }),
];

test("the envelope the planner targets is the program's per-step envelope", () => {
  assert.equal(MEASURED_COST_MODEL.envelope, NATIVE_PROOF_STEP_COMPUTE_UNITS);
  assert.equal(MEASURED_COST_MODEL.envelope, 1_300_000);
});

test("the legacy schedule is the program's default 56 steps", () => {
  for (const [name, ell, r] of cases.slice(0, 5)) {
    const plan = planAdvance(ell, r, "legacy");
    assert.equal(plan.length, NATIVE_PROOF_STEPS, name);
    assert.equal(plan.length, 56, name);
  }
});

test("every batched transaction stays at or below 1.3M CU by the measured model", () => {
  for (const [name, ell, r] of cases) for (const tx of planAdvance(ell, r, "batched")) {
    assert.ok(tx.cost <= 1_300_000, `${name}: ${tx.phase}@${tx.start} work ${tx.work} costs ${tx.cost}`);
    assert.ok(tx.work >= 1 && tx.work <= 256, name);
  }
  // Recompute independently of the planner's cached cost.
  for (const [name, ell, r] of cases) for (const tx of planAdvance(ell, r, "batched")) {
    const cost = tx.phase === "primality" ? primalityCost(tx.work)
      : tx.phase === "combined" ? combinedCost(ell, r, tx.start, tx.work) : tx.cost;
    assert.ok(cost <= 1_300_000, name);
  }
});

test("batched total work equals the legacy total and covers every round and bit once", () => {
  for (const [name, ell, r] of cases) {
    const legacy = planAdvance(ell, r, "legacy"), batched = planAdvance(ell, r, "batched");
    const total = (plan: typeof legacy, phase: string) => plan.filter((t) => t.phase === phase).reduce((a, t) => a + t.work, 0);
    for (const phase of ["bind", "primality", "residual", "combined"])
      assert.equal(total(batched, phase), total(legacy, phase), `${name} ${phase}`);
    assert.equal(total(batched, "primality"), PRIMALITY_ROUNDS);
    assert.equal(total(batched, "combined"), EXPONENT_BITS);
    for (const phase of ["primality", "combined"]) {
      let next = 0;
      for (const tx of batched.filter((t) => t.phase === phase)) { assert.equal(tx.start, next, `${name} ${phase} gap`); next += tx.work; }
      assert.equal(next, phase === "primality" ? PRIMALITY_ROUNDS : EXPONENT_BITS);
    }
    const bits = new Uint8Array(EXPONENT_BITS);
    for (const tx of batched.filter((t) => t.phase === "combined")) for (let b = tx.start; b < tx.start + tx.work; b++) bits[b]!++;
    assert.ok(bits.every((count) => count === 1), `${name}: bit coverage`);
  }
});

test("batched cuts the advance count: 4 rounds per primality step, ~9-10 bits per combined step", () => {
  let worst = 0, sum = 0, n = 0;
  for (const [name, ell, r] of cases) {
    const plan = planAdvance(ell, r, "batched");
    assert.equal(plan.filter((t) => t.phase === "primality").length, 16, name);
    assert.ok(plan.filter((t) => t.phase === "primality").every((t) => t.work === 4), name);
    const combined = plan.filter((t) => t.phase === "combined").length;
    assert.ok(combined <= 32, `${name}: ${combined}`);
    if (name.startsWith("random")) { sum += plan.length; n++; worst = Math.max(worst, plan.length); }
  }
  assert.equal(planAdvance(ONES, ONES, "batched").length, 1 + 16 + 1 + 32);
  assert.ok(sum / n < 48, `mean batched advance count ${sum / n}`);
  assert.ok(worst <= 50, `worst random batched advance count ${worst}`);
});

test("nextAdvanceStep walks the on-chain phase machine to the same schedule", () => {
  for (const [name, ell, r] of cases.slice(0, 20)) for (const mode of ["batched", "legacy"] as const) {
    const data = new Array<number>(1168).fill(0);
    for (let i = 0; i < 32; i++) data[PRIME_RANGE[0] + i] = Number((ell >> BigInt(8 * i)) & 0xffn);
    const residual = Array.from({ length: 32 }, (_, i) => Number((r >> BigInt(8 * i)) & 0xffn));
    const core: { phase: bigint; nextRound: bigint; processedBits: bigint; data: number[]; residual: number[] } = { phase: ADVANCE_PHASE.BIND, nextRound: 0n, processedBits: 0n, data, residual: new Array<number>(32).fill(0) };
    const walked: Array<number | undefined> = [];
    while (core.phase !== ADVANCE_PHASE.VERIFIED) {
      const step = nextAdvanceStep(core, mode);
      assert.equal(step.phase, core.phase);
      walked.push(step.work);
      // Mirror verifier::advance_batch (None = 3 rounds / 8 bits).
      if (core.phase === ADVANCE_PHASE.BIND) core.phase = ADVANCE_PHASE.PRIMALITY;
      else if (core.phase === ADVANCE_PHASE.PRIMALITY) {
        core.nextRound = BigInt(Math.min(64, Number(core.nextRound) + (step.work ?? 3)));
        if (core.nextRound === 64n) core.phase = ADVANCE_PHASE.RESIDUAL;
      } else if (core.phase === ADVANCE_PHASE.RESIDUAL) { core.residual = residual; core.phase = ADVANCE_PHASE.COMBINED_POWER; }
      else {
        core.processedBits = BigInt(Math.min(256, Number(core.processedBits) + (step.work ?? 8)));
        if (core.processedBits === 256n) core.phase = ADVANCE_PHASE.VERIFIED;
      }
    }
    const plan = planAdvance(ell, r, mode);
    assert.equal(walked.length, plan.length, `${name} ${mode}`);
    if (mode === "legacy") assert.ok(walked.every((w) => w === undefined));
    else plan.forEach((tx, i) => assert.equal(walked[i] ?? (tx.phase === "bind" || tx.phase === "residual" ? 1 : -1), tx.work, `${name} #${i}`));
  }
});

test("CLAIM_ADVANCE_MODE defaults to batched; legacy is one flag away; typos are refused", () => {
  assert.equal(advanceModeFromEnv({}), "batched");
  assert.equal(advanceModeFromEnv({ CLAIM_ADVANCE_MODE: "" }), "batched");
  assert.equal(advanceModeFromEnv({ CLAIM_ADVANCE_MODE: "batched" }), "batched");
  assert.equal(advanceModeFromEnv({ CLAIM_ADVANCE_MODE: "legacy" }), "legacy");
  assert.equal(advanceModeFromEnv({ CLAIM_ADVANCE_MODE: " LEGACY " }), "legacy");
  assert.throws(() => advanceModeFromEnv({ CLAIM_ADVANCE_MODE: "legasy" }));
});
