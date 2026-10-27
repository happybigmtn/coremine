# Claim cadence setting and claim cost model (design)

Status: design only. Devnet only. No program change, no deploy, no transaction.
Base: coremine `1248a9e8`. Layers on the claim-batching work
(`crypto/claim-batch-advance-20261027`, `CLAIM_ADVANCE_MODE=batched|legacy`).
Requirement (G, 2026-10-27 15:25 ET): the number of claims per day is a user setting in the
miner client, and the user sees the gas cost of each choice.

All file:line references are to `1248a9e8` unless marked *(batch)*, which means
`solana/client/advance-planner.ts` on `crypto/claim-batch-advance-20261027` @ `3e15e3a`
(local on r; not pushed at the time of writing).

## 0. Facts this design rests on

| Fact | Source |
|---|---|
| One claim = one epoch. No carry-over: a skipped epoch's share goes to that epoch's claimants. | `settlement.rs:116-119` (reward = `epoch.budget / epoch.count`) |
| Commit only inside the work window (`start + workWindow`, 900 s on devnet). | `lifecycle.rs:5-12, 60-64`; `devnet-r3.json:16` |
| Proof upload, steps and admission only inside the proof window (1,800 s). | `native.rs:218-223`; `devnet-r3.json:17` |
| Epochs are created on demand as `latest_epoch + 1`, by any payer, once the previous commit window is over (or its unseeded hash expired). `start_time` is the chain clock (`Clock::unix_timestamp`). | `native.rs:226-306` (start_time at `:300`); `lifecycle.rs:76-81` |
| Epoch budget = `epochBudget >> floor((place-1) / eraLength)`, `place = seeded_count + 1`, 0 from era 76. Devnet: 1e9 base units (1,000 CMR3, 6 decimals), eraLength 3,500. | `native.rs:291-295`; `emission.rs:13, 46-65`; `devnet-r3.json:12-14` |
| Legacy claim = 66 txs: commit 1, begin 1, uploads 5 (`ceil(1168/256)`), advance 56, admit 1, collect 1, cleanup 1. | `native-constants.ts:13-25`; `idl/coremine.json:4775-4788` |
| Batched advance count is decided per tx by the planner from the proof's public exponent bits (`ℓ`, `r`), envelope 1.3M CU. | *(batch)* `advance-planner.ts:44-53, 110-154` |
| Priority price = p75 of `getRecentPrioritizationFees(writable accounts)`, capped at `budget.maximumPriorityMicroLamports`. | `transactions.ts:265-274` |
| CU limit = the step envelope (1.3M) for `advance:*`, else `ceil(measured × 1.1)` ≤ 1.4M. | `native-client.ts:1160`; `transactions.ts:312-321` |
| Devnet worker cap is `"0"` micro-lamports, so priority is 0 whatever p75 says. | `worker.json` `budget.maximumPriorityMicroLamports` |
| 5,000 lamports per signature, 1 signature per tx (payer). Measured on devnet. | devnet epoch-366 claim txs (claim-gas notes) |
| Refundable rent held per claim: 15,036,800 lamports (commitment + verification + claim), refunded at cleanup. | `native-client.ts:1012-1040` (`miningRent`); devnet measurement |
| Collect creates the recipient ATA when missing (payer pays, not refunded to payer). | `native.rs:755-770` |
| Worker opens a new journey only when the newest is `waiting-finality`; selection is permanent per journey directory. | `worker.ts:552-566`; `native-client.ts:522-536` |

**Planner check (new finding).** Running `planAdvance(ℓ, r, "batched")` *(batch)* over 5,000 random
256-bit exponent pairs gives advance counts min 45 / mean 47.2 / p95 48 / max 49 (theoretical
35..50), worst modelled tx 1,267,000 CU. So with the planner as committed, a batched claim is
**about 57 txs (55-59), not 54**. The cost model must use the planner's distribution, not a
literal; the miner-01 canary measurement settles the real number.

## 1. Setting: claims per day

### 1.1 Config fields

New optional block in `worker.json` (`NativeWorkerConfigV1`, parsed in `loadConfig`,
`worker.ts:111-180`). All numbers are canonical decimal strings, as elsewhere in this file.

| Field | Type | Default | Validation |
|---|---|---|---|
| `cadence` | object, optional | absent = `{ "claimsPerDay": "every_epoch" }` | only the keys below; unknown key → `invalid_config` |
| `cadence.version` | `1` | `1` | must be 1 |
| `cadence.claimsPerDay` | `"every_epoch" \| "paused" \| "1".."96"` | `"every_epoch"` | canonical decimal `^[1-9][0-9]?$`, value 1..96; `"96"` is normalized to `"every_epoch"`; `"0"`, `"97"`, `"01"`, JSON numbers, floats → `invalid_config` |
| `cadence.phaseSeconds` | `"auto" \| "0".."86399"` | `"auto"` | canonical decimal < 86,400; applied modulo the slot length |
| `cadence.rewardPrice` | `null \| { "lamportsPerWholeToken": "<u64>", "source": "<string>" }` | `null` | u64 decimal > 0; `source` nonempty, ≤ 64 chars |
| `cadence.trailingEpochs` | `"1".."96"` | `"8"` | K for the claimant average (§2.4) |

Live override: `<stateRoot>/cadence-v1.json` with the same `cadence` object. The UI writes it
atomically (write temp + rename). The worker re-reads it once per loop round (no RPC); if
present and valid it wins over `worker.json`; if invalid the worker keeps the last valid
setting and logs `{"cadence_refused": {...}}` once. `cadence` is **not** part of the state-root
binding (`worker.ts:324-338`), so a change never invalidates journals.

Devnet gate: any value other than `"every_epoch"` is refused (`invalid_config`,
`detail: "cadence_devnet_only"`) unless the deployment's genesis equals the devnet r3 genesis
(`devnet-r3.json:7`). The setting ships with the batching lane; `CLAIM_ADVANCE_MODE` is
orthogonal (both modes work).

UI-facing type (`solana/client/cadence.ts`):

```ts
export type ClaimsPerDay = "every_epoch" | "paused" | number; // number: integer 1..95 (96 → "every_epoch")
export interface CadenceSettingV1 {
  version: 1;
  claimsPerDay: ClaimsPerDay;
  phaseSeconds: "auto" | number;          // 0..86399
  rewardPrice: { lamportsPerWholeToken: bigint; source: string } | null;
  trailingEpochs: number;                 // 1..96
}
export function parseCadence(raw: unknown, genesis: string): CadenceSettingV1; // throws Refused("invalid_config")
```

### 1.2 Schedule algorithm (deterministic, timezone- and DST-free)

Time is the epoch's on-chain `start_time` (unix seconds from `Clock`), never the miner's
wall clock or a calendar day. A "day" is 86,400 unix seconds.

For `claimsPerDay = N` (1..95):

```
L      = 86400 / N                                  (rational slot length, ≥ 909.47 s)
φ      = phaseSeconds if set, else
         u64be(sha256("coremine-cadence-v1" ‖ genesis ‖ currency ‖ recipient)[0..8]) mod floor(L)
slot(t) = floor((t − φ) · N / 86400)                (bigint, floor division; exactly N increments per 86,400 s)
work(e) ⇔ lastWorkedStart = null  ∨  slot(start_e) > slot(lastWorkedStart)
```

`lastWorkedStart` is persisted in worker state (`state.cadence.lastWorkedStart`, string u64)
the moment a journey **selects** an epoch, before any commit, so a failed or expired journey
still consumes its slot (no retry storm, cost stays bounded at N per day).

Properties:
- Exactly one worked epoch per slot at most; at most N per any 86,400 s window (+1 at a setting
  change, §3.4). Effective claims/day = `min(N, epochsPerDay)`.
- If the first epoch of a slot is missed (downtime, unseeded epoch, refused budget), the next
  workable epoch in the same slot is taken: catch-up within the slot, never across slots.
- Abandoned unseeded epochs (`hash_expired` restart, `native.rs:249-262`) do not eat a slot,
  because only selection updates `lastWorkedStart`.
- `every_epoch` bypasses the rule (today's behavior). `N = 96` would be equivalent because epoch
  starts are ≥ 900 s apart except after a hash-expired restart, so it is normalized away.
- Jitter policy: deterministic phase only (hash of genesis, currency, recipient), no random
  jitter. It spreads miners that pick the same N across different epochs (better for them:
  reward is `budget / count`) and is reproducible on restart and in tests. A user may pin it
  with `phaseSeconds`.

Next due time (for idle sleeping and UI "next claim at"):
`tNext = φ + ceil((slot(lastWorkedStart) + 1) · 86400 / N)`.

### 1.3 How the worker skips (no squarings, no commit, no tx)

1. **Gate before a journey opens.** In the main loop (`worker.ts:562-566`), the condition that
   pushes `journeyName(state.next)` gains `&& await cadenceAllows()`:
   - `paused` → false without RPC.
   - `every_epoch` → true.
   - `N` → read `currency` (latest_epoch, last_seeded_epoch) and the latest epoch account at
     `confirmed`. Candidate start time = latest epoch's `start_time` if its commit window is
     still open with the bootstrap's minimum time budget left (`windowBudget`,
     `devnet-r3.json:22-31`); otherwise the chain time now (a new epoch would start now).
     Allowed iff `work(candidate)`. Because `slot` is monotone, an epoch the miner itself starts
     at or after `tNext` is always selected.
   When false: no journey directory is created, `state.next` does not move, the miner
   executable is never spawned, nothing is signed. Open journeys still finish. The loop sleeps
   `min(pollIntervalMs × 10, tNext − now, latest commit_deadline − now)`.
2. **Hard check at selection.** `openNativeMiningV1` / `stepNativeEpochV1` take an optional
   `admitEpoch(startTime: bigint) => boolean`. If the epoch the bootstrap would select fails
   it, the bootstrap returns `{ state: "cadence-wait" }` before persisting a selection and
   before any commit, so the directory is reused next round. This only guards races (another
   payer starts an epoch between the gate read and selection).
3. **Persist on selection.** When `opened.phase === "mining"` (`worker.ts:508-521`), set
   `state.cadence = { lastWorkedStart, lastWorkedEpoch }` and `store.save(state)` before the
   first `client.tick()`. The state validator (`worker.ts:331-356`) accepts this optional key;
   older states without it read as `null`.

Compute saved: a skipped epoch runs no squarings (`squarings` 20,000,000 per epoch,
`devnet-r3.json:15`), so CPU falls by `1 − N/96`.

### 1.4 Status

`worker.ts status` adds `cadence: { claimsPerDay, phaseSeconds, lastWorkedEpoch,
lastWorkedStart, nextDueTime, source: "worker.json" | "cadence-v1.json" }` and, when the cost
model loads, `costQuote` (§2.6). A new read-only action `worker.ts quote --config <file>
[--claims-per-day <v>]` prints quotes for one or all options; it signs and sends nothing.

## 2. Cost model module (`solana/client/claim-cost.ts`)

One source of truth: the worker status, the `quote` action and the UI all call this module.
IO lives in `loadClaimCostInputs`; every formula lives in the pure `quoteCadence`.

### 2.1 Types and API

```ts
import type { AdvanceMode } from "./advance-planner.ts";

export interface TxCountEstimate {         // per claim, this build and mode
  fixed: number;                           // commit 1 + begin 1 + uploads + admit 1 + collect 1 + cleanup 1
  advance: { min: number; mean: number; p95: number; max: number };
  total: { min: number; mean: number; p95: number; max: number };
  starterExtra: number;                    // +2 (start, seed) when this payer starts the epoch
  cleanupFallbackExtra: number;            // +2 when atomic cleanup is refused (3 closes)
  source: "planner" | "legacy-constants";
}
export interface PriorityQuote {
  p75MicroLamports: bigint;                // raw p75 over the claim's writable accounts
  capMicroLamports: bigint;                // budget.maximumPriorityMicroLamports
  effectiveMicroLamports: bigint;          // min(p75, cap)
  capped: boolean;
  sampledAtMs: number;
}
export interface ComputeUnitProfile {      // per-tx CU *limits* (what the fee is charged on)
  advance: number;                         // NATIVE_PROOF_STEP_COMPUTE_UNITS (1,300,000)
  nonAdvance: { commit: number; begin: number; upload: number; admit: number; collect: number; cleanup: number };
  source: "journal" | "upper-bound";       // upper bound = 1,400,000 until journals record limits
}
export interface RewardQuote {
  nextEpochBudget: bigint;                 // base units
  era: bigint; decimals: number;
  meanClaimants: number;                   // Ĉ, §2.4
  claimantsSource: "trailing" | "none";
  epochsPerDay: number;                    // measured epoch cadence, ≤ 96
  trailing: Array<{ number: bigint; count: bigint; startTime: bigint; minedByUs: boolean }>;
}
export interface RentQuote {
  refundablePerClaimLamports: bigint;      // commitment + verification + claim
  parts: { commitment: bigint; verification: bigint; claim: bigint };
  holdSeconds: number;                     // commit → cleanup
  ataOneOffLamports: bigint;               // 0 when the recipient ATA exists
}
export interface PriceQuote { lamportsPerWholeToken: bigint; source: string; asOfMs: number }
export type PriceSource = () => Promise<PriceQuote | null>;   // null: unpriced (devnet default)

export interface ClaimCostInputsV1 {
  version: 1;
  mode: AdvanceMode;
  programSha256: string;
  txs: TxCountEstimate;
  signaturesPerTx: number;                 // 1
  lamportsPerSignature: bigint;            // 5,000 on devnet
  priority: PriorityQuote;
  cu: ComputeUnitProfile;
  rent: RentQuote;
  reward: RewardQuote;
  price: PriceQuote | null;
}
export interface LamportRange { expected: bigint; worst: bigint }   // worst: max txs, priority at cap
export type CostWarningCode =
  | "REWARD_BELOW_GAS" | "REWARD_BELOW_GAS_AT_CAP" | "NO_REWARD" | "CLAIMANTS_UNKNOWN"
  | "UNPRICED" | "ATA_ONE_OFF" | "PRIORITY_CAPPED";
export interface CostWarning { code: CostWarningCode; level: "warn" | "info"; detail: string }
export interface CadenceQuoteV1 {
  setting: ClaimsPerDay;
  claimsPerDay: number;                    // n_d
  txsPerClaim: TxCountEstimate["total"];
  lamportsPerClaim: LamportRange;
  lamportsPerDay: LamportRange;
  oneOffLamports: bigint;                  // ATA, not in per-claim/per-day
  rewardPerClaimBaseUnits: bigint;
  rewardPerDayBaseUnits: bigint;
  rewardPerClaimLamports: bigint | null;   // null when unpriced
  rewardPerDayLamports: bigint | null;
  shareForfeited: number;                  // 1 − n_d/96
  rentHeldPerClaimLamports: bigint;
  rentHoldSeconds: number;
  peakRentHeldLamports: bigint;
  computeSavedFraction: number;            // 1 − n_d/epochsPerDay
  warnings: CostWarning[];
}

export function estimateTxsPerClaim(mode: AdvanceMode): TxCountEstimate;            // pure, from the planner
export async function loadClaimCostInputs(ctx: {
  rpc: NativeRpc; program: Program<Solana>; config: NativeWorkerConfigV1;
  payer: Address; recipient: Address; mode: AdvanceMode;
  priceSource?: PriceSource; trailingEpochs?: number; cache?: ClaimCostCache; nowMs?: () => number;
}): Promise<ClaimCostInputsV1>;                                                      // reads only
export function quoteCadence(inputs: ClaimCostInputsV1, setting: ClaimsPerDay): CadenceQuoteV1;   // pure
export function quoteCadenceOptions(inputs: ClaimCostInputsV1,
  settings?: ClaimsPerDay[]): CadenceQuoteV1[];   // default: every_epoch, 48, 24, 12, 6, 4, 2, 1, paused
export class ClaimCostCache { constructor(ttl?: Partial<CacheTtl>); invalidate(key?: keyof CacheTtl): void }
```

### 2.2 Formulas

Notation: `n_d` claims per day, `T` txs per claim, `σ` signatures per tx, `λ` lamports per
signature, `p` effective priority (µlamports/CU), `CU_i` the CU limit of tx `i`.

- **Txs per claim (planner-derived).**
  `fixed = 1 (commit) + 1 (begin) + ceil(NATIVE_PROOF_BYTES / NATIVE_PROOF_UPLOAD_BYTES) + 1 (admit) + 1 (collect) + 1 (cleanup)` = 10.
  `legacy: A = NATIVE_PROOF_STEPS` (56, IDL) → `T = 66`.
  `batched: A = |planAdvance(ℓ, r, "batched")|` *(batch)* `:139-154`. Before a proof exists
  ℓ and r are unknown, so `estimateTxsPerClaim` computes the exact distribution of `A` by a DP
  over the 256 exponent positions with P(position costs 2 ops) = 3/4 (a bit of ℓ or r set),
  using the planner's own `primalityWork`/`combinedWork` limits and `MEASURED_COST_MODEL`
  (no literal counts). Today's model gives mean ≈ 47.2 → `T ≈ 57`. Once `begin` and the
  residual step have run, an in-flight claim's exact `A` is `planAdvance` on its real ℓ, r.
  `T_expected = fixed + mean(A)`; `T_worst = fixed + max(A) + starterExtra + cleanupFallbackExtra`.
- **Fee per tx.** `f_i = σ·λ + ceil(CU_i · p / 1,000,000)`.
- **Priority.** `p = min(p75(getRecentPrioritizationFees(W)), cap)` where `W` = payer, currency,
  epoch, verification, claim (the claim's writable set), as `transactions.ts:265-274`.
  `p_worst = cap`.
- **SOL per claim.**
  `C_exp = T_exp·σ·λ + ceil(p·(A_mean·CU_adv + ΣCU_nonadv)/1e6)`;
  `C_worst = T_worst·σ·λ + ceil(cap·(A_max·CU_adv + ΣCU_nonadv + starter/cleanup extras·1.4M)/1e6)`.
- **Claims per day.** `every_epoch: n_d = epochsPerDay` (= 86400 / mean start-to-start gap of
  the trailing K epochs, ≤ 96); `N: n_d = min(N, epochsPerDay)`; `paused: n_d = 0`.
- **SOL per day.** `D = n_d · C` (expected and worst).
- **Expected reward per epoch.** `B = epochBudget >> floor(seeded_count / eraLength)` (0 when
  era ≥ 76), `R = floor(B / Ĉ)` base units, with Ĉ from §2.4. Per day: `n_d · R`.
- **Valued reward.** `R_lamports = floor(R · lamportsPerWholeToken / 10^decimals)` when a price
  is set; otherwise null.
- **Share forfeited.** `1 − n_d / 96` (as specified; the UI may also show `1 − n_d/epochsPerDay`).
- **Rent.** `H = rent(commitment) + rent(verification) + rent(claim)` with
  `rent(x) = getMinimumBalanceForRentExemption(program.account.x.size)` (measured 15,036,800).
  `holdSeconds = workWindow + proofWindow − (sequentialWorkSeconds + seedFinalitySeconds)
  + cleanupLatency` (≈ 2700 − 150 + 30 ≈ 2,580 s on devnet; replaced by the journal median of
  commit→cleanup once K journeys exist).
  `peakRentHeld = H · min(3, ceil(holdSeconds / max(86400/n_d, 900)))` (the worker overlaps at
  most the journeys still in their windows).
- **One-off.** `ataOneOff = ataExists ? 0 : rent(tokenAccountSize)` (classic Token: 165 bytes,
  2,039,280 lamports), charged on the first collect only, shown separately.

Devnet today (p = 0, σ = 1, λ = 5,000): legacy 330,000 lamports/claim (0.00033 SOL),
31.68M/day at 96 (0.0317 SOL); batched ≈ 285,000/claim, ≈ 0.0274 SOL/day at 96;
N = 24 → ≈ 0.0068 SOL/day; N = 1 → ≈ 0.000285 SOL/day.
Reward per claim does not depend on N (only on Ĉ), so N changes total spend and compute, not
the reward-to-gas ratio.

### 2.3 Data sources

| Input | Source |
|---|---|
| `NATIVE_PROOF_BYTES`, `NATIVE_PROOF_STEPS`, step envelope | IDL constants via `native-constants.ts:13-17` |
| Upload size 256 | `native-constants.ts:19` |
| Batched advance distribution | `advance-planner.ts` *(batch)* `primalityWork`, `combinedWork`, `planAdvance`, `MEASURED_COST_MODEL` |
| Mode | `advanceModeFromEnv` *(batch)* `:58-63` |
| `λ` | `getFeeForMessage` of a 1-signer, 0-priority probe (same construction as `worker.ts:281-290`) minus nothing (priority 0) |
| `σ` | signer count of the compiled message (1 for every worker tx) |
| p75 | `getRecentPrioritizationFees(W)`, `transactions.ts:265-270` |
| cap | `config.budget.maximumPriorityMicroLamports` (`worker.ts:154`) |
| CU limits | advance: `NATIVE_PROOF_STEP_COMPUTE_UNITS` (`native-client.ts:1160`); non-advance: journal `computeUnitLimit` (new field written by `submitInstructions`, `transactions.ts:317`) else 1,400,000 upper bound |
| `epochBudget`, `eraLength`, `seeded_count`, `decimals`, `latest_epoch` | `program.account.nativeCurrency.fetch(currency)` (`state/native.rs:22-46`) |
| `count`, `start_time`, `proof_deadline` | `program.account.nativeEpoch.fetchNullable(PDA("native-epoch", currency, number))` for the last K numbers (`state/native.rs:49-66`) |
| Rent sizes | `program.account.{nativeCommitment,nativeVerification,nativeClaim}.size` + `getMinimumBalanceForRentExemption` (`native-client.ts:1014-1022`) |
| ATA exists | `getAccountInfo(ATA(recipient, mint, tokenProgram))` |
| Price | `PriceSource` plug-in; `cadence.rewardPrice` static source; default null on devnet |
| Observed fees (check only) | journal `feeLamports` per journey (`worker.ts:605-641`, status totals) |

All reads at `confirmed` (counts at `finalized`, as `worker.ts:687`). The module never signs,
never calls `sendTransaction`, never requests an airdrop.

### 2.4 Claimant count

`count` is final only once an epoch's proof window closed. Ĉ = mean over the last K epochs with
`proof_deadline ≤ now` that still exist, of `count_e + (minedByUs_e ? 0 : 1)` (our own claim
would add one where we did not mine). Default K = 8 (2 hours). Epochs whose account was retired
are skipped and the window extends back up to 4K numbers. If none are found:
`claimantsSource = "none"`, Ĉ = 1, reward shown as an upper bound, warning `CLAIMANTS_UNKNOWN`.

### 2.5 Caching and refresh

| Key | TTL / trigger |
|---|---|
| `txs` (planner distribution) | per process; keyed by mode + `MEASURED_COST_MODEL` hash |
| rent sizes and rent-exempt minimums | per `programSha256`; rent rate 24 h |
| `λ` | 1 h |
| p75 priority | 60 s (UI refresh no faster than 30 s) |
| currency (budget, era, seeded_count) | 300 s or when `latest_epoch` changes |
| trailing counts / epochsPerDay | when a new epoch passes its proof deadline (≈ every 15 min) |
| ATA exists | until true, then forever |
| price | the source's own `asOfMs`; stale after 15 min → treated as null |

The UI reads quotes from `worker.ts quote` (or imports the module); the worker logs a quote at
start and on each setting change.

### 2.6 Warning rule

Evaluated per claim, with the same inputs for every option:

- price null → `UNPRICED` (info): "reward in CMR3, gas in SOL; set a price to compare". No comparison.
- `R_lamports < C_exp` → `REWARD_BELOW_GAS` (warn): show both and the ratio.
- `C_exp ≤ R_lamports < C_worst` → `REWARD_BELOW_GAS_AT_CAP` (info).
- `B = 0` → `NO_REWARD` (warn), regardless of price.
- `p75 > cap` → `PRIORITY_CAPPED` (info): txs may land slower; cost shown at the cap.
- ATA missing → `ATA_ONE_OFF` (info) with the one-off lamports.
Warnings never change the setting; auto-pause is out of scope.

## 3. Edge cases

1. **Claimant count unknown before close.** Use the trailing mean (§2.4), never the live
   epoch's partial `count`.
2. **Priority 0 on devnet.** Cap `"0"` forces `p = 0`; quotes show `capped: true` when p75 > 0.
   For a mainnet-like view the UI can pass a hypothetical cap to `quoteCadence` via a cloned
   inputs object; that is labelled "scenario", never "measured".
3. **ATA creation one-off.** Shown as `oneOffLamports`, never amortized into per-claim cost;
   disappears once the ATA exists.
4. **Mid-day setting change.** Takes effect at the next gate check (≤ one loop round). The rule
   compares slots under the *current* N against the persisted `lastWorkedStart`, so: raising N
   can allow a claim immediately; lowering N waits for the next slot. Bound: at most one extra
   claim in the 86,400 s window spanning the change. Journeys already open finish. The phase
   is recomputed for the new N.
5. **Pause.** No new journeys, no RPC from the gate; open journeys run to collect and cleanup so
   rent is refunded and rewards are collected. Unpausing resumes at the next due slot
   (`lastWorkedStart` is kept). Distinct from journey control's `paused` (`worker.ts:577-580`).
6. **Epoch starter.** If no one else starts the next epoch, the worker does, adding 2 txs and the
   epoch account's rent (refunded when the epoch retires, much later). Counted in `C_worst` and
   in `starterExtra`; the expected case uses the trailing fraction of our journeys that sent
   `epoch-start:*`.
7. **Cleanup fallback.** A validator refusing atomic cleanup costs 3 closes (`native-constants.ts:22-25`); worst case only.
8. **Epochs slower than 15 min.** `n_d` uses measured `epochsPerDay`, so "every epoch" may be < 96.
9. **Era boundary.** `B` halves at `seeded_count` multiples of 3,500; quotes refresh on epoch change.
10. **`epochLimit`.** Still applies on top of the cadence.

## 4. Acceptance tests (collective lane)

1. **Config.** `parseCadence` accepts `every_epoch`, `paused`, `"1"`..`"95"`; `"96"` → `every_epoch`;
   refuses `"0"`, `"97"`, `"01"`, `1` (number), `"1.5"`, unknown keys; non-devnet genesis with
   anything but `every_epoch` → `invalid_config`/`cadence_devnet_only`. Missing block = today.
2. **Schedule.** Synthetic chain, 7 days, epoch gaps drawn 900..960 s: for every N in 1..95,
   worked per 86,400 s window ∈ [min(N, epochs) − 1, min(N, epochs) + 0]; identical inputs →
   identical worked set; restart from persisted state mid-run → identical set; a hash-expired
   unseeded epoch does not consume a slot; 1,000 recipients with N = 4 spread across ≥ 90% of
   distinct epochs of a slot (phase hash works).
3. **Mid-day change.** 24 → 4 and 4 → 24 at random times: ≤ 1 extra claim in the spanning window.
4. **Skip does nothing.** Fake RPC + spy miner executable: for an unselected epoch, zero miner
   spawns, zero `sendTransaction`, no journey directory, `state.next` unchanged. A race test
   where the epoch flips between gate and selection ends in `cadence-wait` with no commit.
5. **Pause.** An open journey completes collect + cleanup; no new journey opens for 4 simulated
   hours; unpause opens at the next due slot.
6. **Cost formulas (golden, pure).** legacy `T = 66`, `C = 330,000`, `D(96) = 31,680,000`;
   batched `T` equals `fixed + DP mean` and moves when `MEASURED_COST_MODEL` changes (no literal
   54/57 in `claim-cost.ts`); priority fixture with cap applied and `ceil(CU·p/1e6)` per tx;
   ATA one-off when missing; era boundary at seeded_count 3,499 vs 3,500; `B = 0` → `NO_REWARD`;
   Ĉ none → `CLAIMANTS_UNKNOWN`; price null → no comparison; price set and `R < C` → `REWARD_BELOW_GAS`.
7. **Planner distribution.** DP mean within 0.2 of a 5,000-sample Monte Carlo of `planAdvance`;
   max ≤ 50; every planned tx ≤ 1,300,000 modelled CU.
8. **Devnet read-only integration** (r or miner-06; never miner-09; not miner-01 during the
   batching canary): `loadClaimCostInputs` returns λ = 5,000, σ = 1, p = 0 (cap 0), rent sum
   15,036,800, B = 1e9 (era 0), Ĉ ≥ 1; an RPC spy proves no send/airdrop/sign.
9. **Canary cross-check.** After miner-01's batched claim: planner expected `T` within ±2 of the
   measured count; journal fee per claim = `T·5,000` at p = 0.
10. **Regression.** Existing client tests and `advance-planner.test.ts` pass; no program,
    IDL or artifact change (`git diff --stat` touches only `solana/client`, `solana/tests`, `docs`).

## 5. Lane ticket

```
Lane: crypto/claim-cadence-20261027  (collective lane, coremine)
Base: crypto/claim-batch-advance-20261027 once pushed to origin; until then 1248a9e8,
      with estimateTxsPerClaim falling back to the legacy IDL constants and a rebase
      onto the batch branch before review.
Landing target: crypto/claim-batch-advance-20261027 (or the lane integration branch Line names).
      NOT main. No PR to main, no deploy, no devnet program upgrade, no transactions from tests.
Spec: docs/claim-cadence-design.md on crypto/claim-cadence-design-20261027.
Scope (client only; no Rust, IDL or artifact change):
  1. solana/client/cadence.ts: parseCadence, slot/work rule, phase hash, nextDueTime.
  2. solana/client/claim-cost.ts: types and API of §2.1, formulas of §2.2, cache of §2.5,
     warnings of §2.6. Advance counts derived from advance-planner.ts, never literals.
  3. worker.ts: optional `cadence` block, live cadence-v1.json override, devnet gate,
     cadence gate before opening a journey, persisted state.cadence, status fields,
     read-only `quote` action. stepNativeEpochV1/openNativeMiningV1: optional admitEpoch.
  4. transactions.ts: journal the chosen computeUnitLimit (no behavior change).
  5. Tests §4.1-4.8 and 4.10; 4.9 after the miner-01 batching canary reports.
Rules: never miner-09; do not touch miner-01 or the batch branch while its canary runs;
  no keys printed or committed; builds/tests on a non-mining miner (miner-06), r is
  control plane only. Default stays "every_epoch", so a worker without the block behaves
  exactly as today.
Done: all listed tests green, diff limited to solana/client, solana/tests and docs,
  report with branch SHA and measured devnet quote (λ, p, rent, B, Ĉ, T).
```
