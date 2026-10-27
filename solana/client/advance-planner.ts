// Client-side batching of the native proof's verifier steps (claim-gas option (a)).
//
// The mining program's `advance_native_proof_batch(expected_sequence, work)` runs the same
// proven phase machine as `advance_native_proof`, only further per transaction: `work` is
// Miller-Rabin rounds in the primality phase and exponent bits in the combined-power phase
// (1..=256; binding and the residual ignore it). The result does not depend on where the chain
// is cut, so the client may pick any split. This planner picks the largest one whose modelled
// compute stays within the program's per-step envelope (1,300,000 CU, epoch prefix included).
//
// The combined-power cost of a bit depends on the public exponent bits of `ℓ` and `r`: one
// 2048-bit Montgomery squaring always, plus one multiplication when either bit is set. Both
// are on chain (`ℓ` in the payload, `r` in `Verification::residual` once the residual step
// has run), so each transaction is costed from the bits it will actually process.
//
// `CLAIM_ADVANCE_MODE=legacy` restores the default step sizes (`advance_native_proof`,
// 3 rounds / 8 bits per transaction); `batched` (the default) uses this planner.

/** Verifier phases, as stored in `Verification::phase` (programs/solana/src/verifier.rs). */
export const ADVANCE_PHASE = { BIND: 0n, PRIMALITY: 1n, RESIDUAL: 2n, VERIFIED: 6n, COMBINED_POWER: 7n } as const;
export const PRIMALITY_ROUNDS = 64;
export const EXPONENT_BITS = 256;
export const LEGACY_ROUNDS_PER_STEP = 3;
export const LEGACY_BITS_PER_STEP = 8;
export const MAXIMUM_STEP_WORK = 256;

/** Measured compute model, rounded up (LiteSVM, 1248a9e8 built with cargo-build-sbf --arch v2 on
 * miner-06, verifier_steps) and cross-checked against devnet: miner-01's epoch-375 claim,
 * 2026-10-27, legacy steps measured 290.4k CU for 1 round and 842.7k for 3 (276.1k/round), and
 * 978.4k-1,214.7k for 8-bit steps of 12-16 Montgomery ops (59.3k/op, ~266.5k fixed with a
 * check prefix, +16.6k when the prefix is `advance_epoch`). `overhead` is the worst
 * non-step CU per transaction seen (compute budget, account loading, introspection, an
 * `advance_epoch` prefix): 1,259k worst LiteSVM tx minus its 1,215.2k step. The model
 * over-estimates a 16-op step by ~36k CU, so a 17-op step (real worst ~1,291k) is never sent. */
export interface AdvanceCostModel {
  envelope: number;          // per-transaction CU limit the client requests and must stay within
  overhead: number;          // non-step CU per transaction, worst case
  primalityFixed: number;    // per primality step (Montgomery params for ℓ)
  primalityRound: number;    // per Miller-Rabin round
  combinedFixed: number;     // per combined step (N's Montgomery params, π, g, π·g conversions)
  montgomeryOp: number;      // one 2048-bit Montgomery squaring or multiplication
  bindStep: number;          // the binding step (operand checks and context binding)
  residualStep: number;      // the residual step (2^T mod ℓ, π·g)
}
export const MEASURED_COST_MODEL: Readonly<AdvanceCostModel> = Object.freeze({
  envelope: 1_300_000,
  overhead: 45_000,
  primalityFixed: 15_000,
  primalityRound: 277_000,
  combinedFixed: 262_000,
  montgomeryOp: 60_000,
  bindStep: 440_000,
  residualStep: 425_000,
});

export type AdvanceMode = "batched" | "legacy";
/** `CLAIM_ADVANCE_MODE`: `batched` (default when unset or empty) or `legacy`. Anything else is
 * refused so a typo cannot silently pick a mode. */
export function advanceModeFromEnv(env: NodeJS.ProcessEnv = process.env): AdvanceMode {
  const value = (env.CLAIM_ADVANCE_MODE ?? "").trim().toLowerCase();
  if (value === "" || value === "batched") return "batched";
  if (value === "legacy") return "legacy";
  throw new Error(`CLAIM_ADVANCE_MODE must be "batched" or "legacy", not ${JSON.stringify(env.CLAIM_ADVANCE_MODE)}`);
}

/** Little-endian bytes to an unsigned bigint. */
export function leBigInt(bytes: ArrayLike<number>): bigint {
  let value = 0n;
  for (let i = bytes.length - 1; i >= 0; i--) value = (value << 8n) | BigInt(bytes[i]! & 0xff);
  return value;
}

/** Whether exponent position `position` (0 = most significant of 256) multiplies. */
function multiplies(ell: bigint, residual: bigint, position: number): boolean {
  const bit = BigInt(EXPONENT_BITS - 1 - position);
  return ((ell >> bit) & 1n) === 1n || ((residual >> bit) & 1n) === 1n;
}

/** Modelled whole-transaction CU of a primality step of `rounds` rounds. */
export function primalityCost(rounds: number, model: AdvanceCostModel = MEASURED_COST_MODEL): number {
  return model.overhead + model.primalityFixed + rounds * model.primalityRound;
}
/** Modelled whole-transaction CU of the combined step over positions [start, start+bits). */
export function combinedCost(ell: bigint, residual: bigint, start: number, bits: number,
  model: AdvanceCostModel = MEASURED_COST_MODEL): number {
  let ops = 0;
  for (let p = start; p < start + bits; p++) ops += multiplies(ell, residual, p) ? 2 : 1;
  return model.overhead + model.combinedFixed + ops * model.montgomeryOp;
}

/** The most Miller-Rabin rounds one transaction can carry from `nextRound`. */
export function primalityWork(nextRound: number, model: AdvanceCostModel = MEASURED_COST_MODEL): number {
  const remaining = PRIMALITY_ROUNDS - nextRound;
  if (!Number.isInteger(nextRound) || remaining <= 0) throw new Error(`No primality rounds left at ${nextRound}`);
  let rounds = 1;
  while (rounds < remaining && primalityCost(rounds + 1, model) <= model.envelope) rounds++;
  if (primalityCost(rounds, model) > model.envelope) throw new Error("One primality round exceeds the envelope");
  return Math.min(rounds, MAXIMUM_STEP_WORK);
}
/** The most exponent bits one transaction can carry from `processed`, costed from the bits. */
export function combinedWork(ell: bigint, residual: bigint, processed: number,
  model: AdvanceCostModel = MEASURED_COST_MODEL): number {
  const remaining = EXPONENT_BITS - processed;
  if (!Number.isInteger(processed) || remaining <= 0) throw new Error(`No exponent bits left at ${processed}`);
  let bits = 1;
  while (bits < remaining && combinedCost(ell, residual, processed, bits + 1, model) <= model.envelope) bits++;
  if (combinedCost(ell, residual, processed, bits, model) > model.envelope) throw new Error("One exponent bit exceeds the envelope");
  return Math.min(bits, MAXIMUM_STEP_WORK);
}

/** The next verifier step for an unverified on-chain `Verification`: `work` undefined means the
 * default instruction (`advance_native_proof`), otherwise `advance_native_proof_batch(work)`. */
export interface AdvanceStep { phase: bigint; work?: number; cost?: number }
export interface VerificationCore {
  phase: bigint; nextRound: bigint; processedBits: bigint;
  data: ArrayLike<number>; residual: ArrayLike<number>;
}
export const PRIME_RANGE = [1024, 1056] as const;
export function nextAdvanceStep(core: VerificationCore, mode: AdvanceMode,
  model: AdvanceCostModel = MEASURED_COST_MODEL): AdvanceStep {
  const phase = BigInt(core.phase);
  if (mode === "legacy" || phase === ADVANCE_PHASE.BIND || phase === ADVANCE_PHASE.RESIDUAL) return { phase };
  if (phase === ADVANCE_PHASE.PRIMALITY) {
    const work = primalityWork(Number(core.nextRound), model);
    return { phase, work, cost: primalityCost(work, model) };
  }
  if (phase === ADVANCE_PHASE.COMBINED_POWER) {
    const ell = leBigInt(Array.from(core.data).slice(PRIME_RANGE[0], PRIME_RANGE[1]));
    const residual = leBigInt(core.residual);
    const processed = Number(core.processedBits);
    const work = combinedWork(ell, residual, processed, model);
    return { phase, work, cost: combinedCost(ell, residual, processed, work, model) };
  }
  // Retired or unknown phases cannot advance; let the program refuse the default step.
  return { phase };
}

/** The whole advance schedule for a proof with exponents `ell` and `residual` (planning and tests). */
export interface PlannedTx { phase: "bind" | "primality" | "residual" | "combined"; start: number; work: number; cost: number }
export function planAdvance(ell: bigint, residual: bigint, mode: AdvanceMode,
  model: AdvanceCostModel = MEASURED_COST_MODEL): PlannedTx[] {
  const plan: PlannedTx[] = [{ phase: "bind", start: 0, work: 1, cost: model.overhead + model.bindStep }];
  for (let round = 0; round < PRIMALITY_ROUNDS;) {
    const work = mode === "legacy" ? Math.min(LEGACY_ROUNDS_PER_STEP, PRIMALITY_ROUNDS - round) : primalityWork(round, model);
    plan.push({ phase: "primality", start: round, work, cost: primalityCost(work, model) });
    round += work;
  }
  plan.push({ phase: "residual", start: 0, work: 1, cost: model.overhead + model.residualStep });
  for (let bit = 0; bit < EXPONENT_BITS;) {
    const work = mode === "legacy" ? Math.min(LEGACY_BITS_PER_STEP, EXPONENT_BITS - bit) : combinedWork(ell, residual, bit, model);
    plan.push({ phase: "combined", start: bit, work, cost: combinedCost(ell, residual, bit, work, model) });
    bit += work;
  }
  return plan;
}
