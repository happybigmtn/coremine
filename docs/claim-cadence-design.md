# Claim cadence setting and claim cost model (design, rev 2)

Status: design plus a reference implementation of the pure cost API
(`solana/client/claim-cost.ts`, tests in `solana/tests/claim-cost.test.ts`). No program change,
no deploy, no transaction. The worker changes in §1.3 are for the lane (§5).
Branch `crypto/claim-cadence-design-20261027`: rev 1 `02c5fdf` (on `1248a9e8`), then a merge
of `origin/crypto/claim-batch-advance-20261027` @ `3e15e3a` (so `advance-planner.ts` is imported,
not vendored), then rev 2.
Requirement (G, 2026-10-27 15:25 ET): the number of claims per day is a user setting, and the
user sees the gas cost of each choice.

## Rev 2 rulings folded in

| Ruling | Where |
|---|---|
| CEO 1 / Design C1: `claimsPerDay` is a mainnet-beta concept too; `every_epoch` stays the default; `cadence_devnet_only` removed **for devnet-configured workers only**: signed writes and applies on `mainnet-beta` are hard-blocked until Security clears MT-114 (Security F1). | §1.1, §4.1 |
| CEO 2 / Design C4: a new N applies from the next round, never an immediate extra claim, never a claim beyond N in the chain day that spans the change. | §1.2, §3.4, §4.3 |
| CEO 3 / Design C3: the 86,400 s chain day with a per-recipient offset is authoritative; the UI only localizes. Quote, quote type and status expose `nextChainDayBoundary`, `nextRoundBoundary`, `roundBoundariesThisChainDay` (unix s) and `claimsUsedThisChainDay`. Supersedes "reset at local midnight". | §1.2, §1.4, §2.1 |
| CEO 4 / Design C5: no reward comparison without a price; the mainnet-beta price source is **reserved for G** (pluggable, no default); devnet is gas only; the mainnet-beta warning is advisory, in Core units, never blocks. | §2.2, §2.6 |
| CEO 5: `claim-cost.ts` is a working reference implementation; tests run on miner-06 (29/29 with advance-planner and docs-sync; tsc clean). | §2, §4 |
| CEO 6: helper `max_claims` mapping. | §6 |
| CEO 7: 66 vs 97 reconciliation. | §7 |
| Design C7: the worker reads the server-side schedule record (by recipient pubkey; writes signed by the in-page mining key, the recipient or a live helper, per the CEO 15:44 ruling and A.5; public reads) instead of `worker.json` / `cadence-v1.json`, reports `cadenceSource` as `server | server-cached | none | local` (Design ruling 16:04, the API sketch's set), falls back to the last verified server record. | §1.1, §1.4 |
| Design C8: `shareForfeited = 1 − n_d / epochsPerDay` (measured), so `every_epoch` gives 0. | §2.2, §4.6 |
| Design C2, C6: UI only; the quote still returns `UNPRICED` and `PRIORITY_CAPPED`. | §2.6 |
| **Security review of the API sketch (2026-10-27, CHANGES-REQUIRED on `889901dc`), mirrored here:** F1 mainnet-beta writes and applies hard-blocked in code (C1 ships to devnet-configured workers only); F2 derived, never-resetting `revision`; F5 revoked helper voids its write (`none`), expired keeps it; F6 one strict verifier; F7 `signCadence` only; N5 operator CLI is the native write source. Full rulings S1–S8 and F3/F4: API sketch §11–§13. | §1.1, §3.10–11, §4, §5 |
| **Security sign-off (2026-10-27): SIGN-OFF-WITH-NITS, devnet only**, against sketch `e64a46e5` and this design `a020a22d`; `mainnet-beta` hard-blocked until MT-114. The cadence-v1 signed template is **frozen** (no rewording, the `Network:` line included). Nits folded in: per-cluster constant table and mixed-message `wrong_cluster` test; N-a mainnet-beta runs `every_epoch` read-only; N-b helper-check limits; N-c checked u64 revision; N-d `96` refused in signed text; N-e in-page key still needs the PDA, RPC failure keeps last good; N-f noble pin and shared test vectors; N-g pointers. | §1.1, §4.1, §4.10, §6 |

The Design spec this answers is `edge` @ `2464dc24` (`.scratch/coremine/spec.md:510`,
`.scratch/coremine/adr/0009-server-held-wallets.md:43`), whose open points were "cadence
refused off devnet, on-chain day slots, reward pricing". Rev 2 closes the first, keeps on-chain
(chain-day) slots per the CEO's ruling 3, and leaves pricing to G.

File:line references are to the branch head unless noted.

## 0. Facts this design rests on

| Fact | Source |
|---|---|
| One claim = one epoch; no carry-over. Reward = `epoch.budget / epoch.count`. | `settlement.rs:116-119` |
| Commit only in the work window (900 s devnet); proof and admission only in the proof window (1,800 s). | `lifecycle.rs:5-12, 60-69`; `native.rs:218-223`; `devnet-r3.json:16-17` |
| Epochs are created on demand as `latest_epoch + 1` once the previous commit window is over (or its unseeded hash expired); `start_time` is the chain clock. | `native.rs:226-306` (`:300`) |
| Budget = `epochBudget >> floor(seeded_count / eraLength)`, 0 from era 76. Devnet 1e9 base units, eraLength 3,500. | `native.rs:291-295`; `emission.rs:13, 46-65`; `devnet-r3.json:12-14` |
| Legacy claim = 66 txs (commit, begin, 5 uploads, 56 advance, admit, collect, cleanup). | `native-constants.ts:13-25`; IDL `NATIVE_PROOF_STEPS = 56` |
| Batched advance: planner packs steps to the 1.3M CU envelope. **Model** (exact DP over the planner's limits): advance 34..50, **mean 47.2**, p95 48 → claim **mean 57.2, p95 58, max 60** (+2 starter, +2 cleanup fallback). **Measured** on devnet miners 01-05, 2026-10-27 at 4:44 PM ET, epochs 375-378, `crypto/claim-batch-advance-20261027` @ `3e15e3a`: **57-58 txs per full claim** (59 when cleanup falls back to three closes), **47-48 advances**, worst **1,245,415 CU**, under the 1.3M envelope. **Estimates use 57.5 txs.** | model: `advance-planner.ts:44-154`; `claim-cost.ts` `advanceTxDistribution`. Measured: `r:~/crypto-ops/claim-gas/memos/claim-batch-canary-20261027.md` |
| Priority = p75 of `getRecentPrioritizationFees`, capped; CU limit 1.3M for advance, else measured × 1.1 ≤ 1.4M. | `transactions.ts:265-274, 312-321`; `native-client.ts:1160` |
| 5,000 lamports per signature, 1 signature, devnet cap `"0"`. | devnet epoch-366 claim; `worker.json` budget |
| Refundable rent per claim 15,036,800 = proof 12,232,640 + claim 1,503,680 + commitment 1,300,480. | `docs/native-solana.md:122-125` |
| Collect creates the recipient ATA when missing (not refunded to the payer). | `native.rs:755-770` |

## 1. Setting: claims per day

### 1.1 Source of the setting (server schedule record)

The worker reads the **server-side schedule record** for its recipient instead of a local
file. Endpoint, auth and payload details: the API sketch on
`crypto/cadence-api-sketch-20261027` (written separately). Properties this design relies on:
keyed by `(cluster, recipient)`, reads public, writes signed.

**Signer (CEO 15:44 ruling, Security A.5 pattern).** A write is signed by the **in-page mining key**
(the key that pays claim fees): either the recipient itself (`signer == recipient`) or a key that is a
**live on-chain helper for that recipient** (`NativeHelper` PDA `["native-helper", currency, recipient,
signer]` exists under the pinned Mine program and `expires` > chain time; §6). The signed text is
domain-separated and carries the domain (site and API origin, cluster, genesis, program, currency),
recipient, signer, setting, previous revision, a nonce, `Issued at` and `Valid until`. The exact
message format, nonce/TTL rules and the signer → recipient binding check are in the API sketch
(§3 canonical signed message, §4 auth); this design does not restate them. A headless native
worker signs with its payer key under the same rules; its only write source is the operator CLI on
that miner (e.g. `coremine cadence set <value>`), run by the operator, never the worker loop (N5).
No generic `sign()` is exposed: only `signCadence({...})`, which builds the template itself (F7).
`signCadence` takes **no network argument**: `Network`, `Genesis`, `Mine program` and `Currency`
all come from **one per-cluster constant table** (API sketch §3.1), one row per cluster, the row
selected by the genesis hash the miner reads from its RPC, never by a config label (N-a). A
message that mixes rows (the devnet genesis with the mainnet `Network:` label, or the reverse) is
rejected by the server **and** by every worker, failing closed with `wrong_cluster`. The signed
cadence-v1 template itself is frozen (Security sign-off); this design does not restate or reword it.
Every verifier (server, browser, native worker) uses `@noble/ed25519` pinned to **exactly
`3.2.0`** (no range), lockfile integrity
`sha512-criDgRlnUA09hchYrTy/JUWPIEap5rZxQe6wDWzRx51oWWpDRcUpuNzlgPxDJaOK6AsW9c0wKcj3rKRv6t+bPQ==`
checked (**confirmed by Security 2026-10-27**; API sketch §13), with `zip215: false`, plus explicit
small-order `A`/`R` and `S ≥ L` rejects; WebCrypto signs only (F6, S8). Pin conditions (Security):
**C1** the library defaults to `zip215: true` (also for `{}` and `{zip215: undefined}`), so
`{zip215: false}` is passed explicitly on every call; **C2** (load-bearing) `zip215: false` does not
reject a small-order `R` (noble only cofactor-checks `A`), so our own code rejects small-order `R`
explicitly; **C3** noble's cofactored check can diverge from dalek `verify_strict` on mixed-torsion
`R`, so only noble verifiers are used for cadence and any Rust or on-chain verifier needs a new
Security review; **C4** sync `verify` throws unless `hashes.sha512` is set, so use `verifyAsync` or
configure `hashes.sha512`. All three verifiers run one **shared edge-case test-vector file** (N-f),
which keeps an `R` = identity, `S = k·a` vector (C2).

**Mainnet-beta hard block (Security F1, N-a, enforced in code).** The cluster is decided from the
**genesis hash**, not from a config label. On `mainnet-beta` the browser miner **and** the native
worker both run `every_epoch` with writes blocked: neither applies any schedule record (logs
`cadence_refused` with reason `cluster_blocked`), and the browser shows `every_epoch` **read-only**
instead of sitting at F0. The server refuses every `mainnet-beta` write (403 `cluster_blocked`) and
**refuses to start** with a `mainnet-beta` configuration. This covers the self path and the helper
path, and holds even after mainnet-beta program and currency ids exist, until Security clears
MT-114. The quote may still show the claims-per-day options for `mainnet-beta`.

Record fields the worker consumes:

| Field | Type | Default | Validation |
|---|---|---|---|
| `cluster` | `"devnet" \| "mainnet-beta"` | — | must equal the deployment's cluster (genesis pinned) |
| `recipient` | base58 address | — | must equal the worker's `recipient` |
| `claimsPerDay` | `"every_epoch" \| "paused" \| "1".."95"` (signed text) | `"every_epoch"` | one spelling per meaning (N-d): the signed text says `every_epoch`, never `96`; every signed-message verifier (server, browser, native) **refuses `"96"`** (`parseSignedClaimsPerDay`). `96` exists only in the UI and local files, where `normalizeClaimsPerDay` maps it to `every_epoch` before signing. `"0"`, `"97"`, `"01"`, floats → refused. A valid value on every network; **applied only on devnet** while F1 holds. |
| `phaseSeconds` | `"auto" \| "0".."86399"` | `"auto"` | chain-day offset; `auto` = §1.2 hash |
| `revision` | u64 decimal string | — | **not signed** (F2): the reader derives `revision := signed Previous revision + 1`, rejects a record whose JSON `revision` differs, and persists the derived value. Never apply a lower revision, or an equal one with different bytes. The persisted revision never resets, including after a restore from backup. `Previous revision + 1` is **checked u64** arithmetic (overflow → refuse, never wrap); TS readers hold it as `BigInt` (`parseRevision`, `nextRevision`) or reject values ≥ 2^53 (N-c) |
| `signed` | `{ message, signature, signer }` | — | the exact signed bytes; the setting is read from `message`, re-verified offline before use (API sketch §7.2) |

Source order, reported in status as `cadenceSource` (Design ruling 16:04: the API sketch's label
set, `server | server-cached | none | local`, used everywhere; sketch §7.3 has the same table):

| Order | `cadenceSource` | Used when | Worker behavior | UI (Design) |
|---|---|---|---|---|
| 1 | `server` | a fresh record that verifies: strict Ed25519 signature by `signer`, `signer` = recipient or a helper whose `NativeHelper` PDA still exists, matching cluster, genesis, program, currency and domain, derived `revision` ≥ last applied; GET 200/304 within the last 5 min | applies it | no notice |
| 2 | `server-cached` | the server is unreachable, 5xx, or returns a record that fails verification → the **last verified server record** (browser: memory only; native: the signed blob at `<stateRoot>/cadence-server-v1.json`, re-verified on load including the PDA-exists check). The worker logs `{"cadence_fallback": {reason}}` once per outage and keeps polling (at most once per 60 s). **Never** used when the record was voided | applies it | quiet notice: "Showing your last saved setting. We couldn't refresh it." |
| 3 | `none` | the server says no schedule (404), **or the record is voided** (signed by a revoked helper, F5), or no verified record was ever seen while `cadenceApi` is set | browser: nothing runs until Confirm; native worker with `cadenceApi`: runs `every_epoch` and reports `none` (Security F5 ruling for native) | F0: not yet confirmed; nothing runs until Confirm |
| 4 | `local` | **only** when `cadenceApi` is absent (fleet and headless miners, today's behavior): the worker's own files, `<stateRoot>/cadence-v1.json` over the `cadence` block of `worker.json`; neither present → `every_epoch` | applies it | quiet notice that the miner is running a local setting that may differ from the saved one |

`local` means the worker's **own file only, never browser storage** (C7): the browser miner has no
`local` source; it holds the schedule in memory and reads it only through the API. When
`cadenceApi` is set, `worker.json`'s `cadence` block and `cadence-v1.json` are ignored and logged
once as `{"cadence_local_ignored": ...}`.

**On `mainnet-beta` (F1, N-a) no row applies:** browser and native both run `every_epoch` with
writes blocked; `cadenceSource` is `none` with reason `cluster_blocked`, and the UI shows
`every_epoch` read-only, not F0.

Mapping from rev 2's names: old `local-fallback` → `server-cached` (the last verified server
record); old `default` → `none` (F0, must confirm). A voided record always reads as `none`, never as
`server-cached` (F5).

**Revoked vs expired helper (Security F5/S3; the worker does exactly what the server does).** A
record signed by a helper whose PDA has been **closed** (`revoke_helper`) is **voided**: it is never
applied and never used as the last saved setting; the source becomes `none`. A record signed by an
**expired** helper (PDA still present) stays in force until overwritten. Accepted residual:
re-registering a revoked helper restores its old write. On `mainnet-beta` nothing is applied (F1).
N-e: a record signed by the reader's **own in-page key** still needs that key's live `NativeHelper`
PDA unless the key **is** the recipient; there is no "my own key" shortcut. A record is voided only
when the PDA is read as absent; if the PDA-check RPC fails (or the two providers disagree), the
reader **keeps the last good record** (`server-cached`) and does not void it. "Keeps the previous
setting" on a verification failure never applies to a voided record: voided is always `none`.

`worker.json` gains an optional `cadenceApi` URL; without it the worker uses `local`. `cadence` is not part of the state-root binding (`worker.ts:324-338`), so a change
never invalidates journals.

UI-facing setting type (exported from `claim-cost.ts`):
`type ClaimsPerDay = "every_epoch" | "paused" | number /* 1..95 */` and
`normalizeClaimsPerDay(value)` (UI and local files; accepts `96`), `parseSignedClaimsPerDay(value)`
(signed text; refuses `96`), and checked u64 revisions `parseRevision` / `nextRevision` (bigint, N-c).

### 1.2 Schedule (chain day authoritative)

Time is always the epoch's on-chain `start_time` (unix seconds). The UI converts the returned
unix boundaries to local time for display only.

```
φ       = phaseSeconds, or u64be(sha256("coremine-cadence-v1"‖genesis‖currency‖recipient)[0..8]) mod 86400
chainDayStart(t) = φ + floor((t − φ)/86400)·86400          nextChainDayBoundary = chainDayStart(t) + 86400
grid(setting)    = N for a number, 96 for every_epoch
slot(t)          = floor((t − φ)·grid/86400)               slotStart(s) = φ + ceil(s·86400/grid)
nextRoundBoundary(t) = slotStart(slot(t) + 1)
```

State persisted per state root (worker state `cadence`): `setting`, `phase`, `revision` (of the
applied server record; a lower or equal revision is never applied), `effectiveFrom`,
`lastWorkedStart`, `workedStarts` (selections in the last two chain days).

```
change(setting', φ', now):  if unchanged → no-op
                            paused       → effectiveFrom = now
                            otherwise    → effectiveFrom = nextRoundBoundary(now) on the new grid and φ'
work(e) ⇔ setting ≠ paused
        ∧ start_e ≥ effectiveFrom
        ∧ (setting = every_epoch
           ∨ ( (lastWorkedStart = null ∨ slot(start_e) > slot(lastWorkedStart))
             ∧ claimsUsedInChainDay(start_e) < N ))
```

`claimsUsedInChainDay(t)` counts `workedStarts` inside `[chainDayStart(t), +86400)` under the
current φ. A selection is recorded (`recordWorked`) before any commit, so a failed or expired
claim still uses its round.

Properties (tested, §4): at most one claim per round; at most N per chain day; no claim between
a change and the next round; after a change, claims in the spanning chain day ≤ max(0, N' − used);
a phase change also starts at the next round of the new grid and the new chain day's count
includes claims made before the change; deterministic and restart-safe; no random jitter (the
per-recipient φ spreads miners). `96` (UI and local files only) is normalized to `every_epoch`;
signed text never carries `96` (N-d).

### 1.3 How the worker skips (lane work)

1. **Gate before a journey opens** (`worker.ts:562-566` gains `&& await cadenceAllows()`):
   `paused` → false with no RPC; otherwise read currency and the latest epoch at `confirmed`,
   take the candidate start (the latest epoch's `start_time` if its commit window still has the
   bootstrap's time budget, else chain time now) and evaluate `work`. When false: no journey
   directory, `state.next` unchanged, no miner process (no squarings), nothing signed; open
   journeys finish; sleep until `min(nextRoundBoundary, latest commit_deadline, 10 × poll)`.
2. **Hard check at selection**: `openNativeMiningV1` / `stepNativeEpochV1` take
   `admitEpoch(start)`; a refused epoch returns `cadence-wait` before any commit.
3. **Persist on selection** (`worker.ts:508-521`): `recordWorked` then `store.save` before the
   first `tick()`. The state decoder (`worker.ts:331-356`) accepts the optional key.
4. **Helper quota** (§6): when payer ≠ recipient, also skip when the helper record would refuse
   `begin` (quota used up or expiry before the epoch's proof deadline).

### 1.4 Status

`worker.ts status` adds `cadence: { claimsPerDay, phase, cadenceSource, revision,
effectiveFrom, lastWorkedEpoch, lastWorkedStart, claimsUsedThisChainDay, nextChainDayBoundary,
nextRoundBoundary }` and `costQuote` (§2). A read-only `worker.ts quote` prints
`quoteCadenceOptions`; it signs and sends nothing.

## 2. Cost model (`solana/client/claim-cost.ts`, implemented)

Pure: `normalizeClaimsPerDay`, schedule functions, `advanceTxDistribution`,
`estimateTxsPerClaim`, `lamportsPerClaim`, `quoteCadence`, `quoteCadenceOptions`.
Read-only IO: `loadClaimCostInputs(reader, options)` over an injected `ClaimCostReader`
(fee quote, recent prioritization fees, rent minimums, currency and epoch accounts, ATA
existence, starter fraction). The worker supplies a reader built on its `NativeRpc` and
`Program`; tests use fixtures.

### 2.1 Types (as implemented)

```ts
type Network = "devnet" | "mainnet-beta";   // Solana cluster names
interface TxCountEstimate { fixed: number; advance: CountSummary; total: CountSummary;
  starterExtra: number; cleanupFallbackExtra: number; source: "planner" | "legacy-constants" }
interface PriorityQuote { p75MicroLamports; capMicroLamports; effectiveMicroLamports: bigint; capped: boolean; sampledAtMs: number }
interface ComputeUnitProfile { advance: number; nonAdvance: number[]; extraTx: number; source: "journal" | "upper-bound" }
interface RewardQuote { nextEpochBudget: bigint; era: bigint; decimals: number; symbol: string;
  meanClaimants: number; claimantsSource: "trailing" | "none"; epochsPerDay: number }
interface RentQuote { refundablePerClaimLamports: bigint; parts: {commitment; verification; claim}; holdSeconds: number; ataOneOffLamports: bigint }
interface PriceQuote { lamportsPerWholeToken: bigint; source: string; asOfMs: number }   // mainnet-beta source RESERVED FOR G
type PriceSource = () => Promise<PriceQuote | null>;
interface ScheduleContext { now: bigint; phase: bigint; state?: CadenceState }
interface ClaimCostInputsV1 { version: 1; network; mode; txs; signaturesPerTx; lamportsPerSignature;
  priority; cu; rent; reward; price: PriceQuote | null; starterFraction: number }
interface CostWarning { code: CostWarningCode; level: "warn" | "info"; blocking: false; detail: string }
interface CadenceQuoteV1 {
  setting; network; claimsPerDay: number; txsPerClaim: CountSummary;
  lamportsPerClaim: { expected; worst }; lamportsPerDay: { expected; worst }; oneOffLamports: bigint;
  rewardPerClaimBaseUnits: bigint | null; rewardPerDayBaseUnits: bigint | null;        // null on devnet
  gasPerClaimInRewardUnits: bigint | null; gasPerDayInRewardUnits: bigint | null;      // null without a price
  shareForfeited: number; computeSavedFraction: number;
  rentHeldPerClaimLamports: bigint; rentHoldSeconds: number; peakRentHeldLamports: bigint;
  nextChainDayBoundary: bigint; nextRoundBoundary: bigint; roundBoundariesThisChainDay: bigint[];  // unix s
  claimsUsedThisChainDay: number; warnings: CostWarning[];
}
function quoteCadence(inputs: ClaimCostInputsV1, setting: ClaimsPerDay, schedule: ScheduleContext): CadenceQuoteV1;
function quoteCadenceOptions(inputs, schedule, settings = ["every_epoch",48,24,12,6,4,2,1,"paused"]): CadenceQuoteV1[];
```

### 2.2 Formulas

- **Txs per claim.** `fixed = commit 1 + begin 1 + ceil(NATIVE_PROOF_BYTES/256) + admit 1 + collect 1 + cleanup 1 = 10`.
  Legacy `A = 1 + ceil(64/3) + 1 + ceil(256/8) = 56` (= IDL `NATIVE_PROOF_STEPS`, asserted).
  Batched `A = 1 + primalityTxs + 1 + combinedTxs`: `primalityTxs` by iterating the planner's
  `primalityWork` (16 today); `combinedTxs` by an exact DP over the 256 exponent positions with
  greedy packing into `maxOps = floor((envelope − overhead − combinedFixed)/montgomeryOp)` (16
  today), a position costing 2 ops with probability 3/4. No literal counts.
  `T_exp = fixed + mean(A) + starterFraction·2`; `T_worst = fixed + max(A) + 2 + 2`.
- **Fee per tx.** `σ·λ + ceil(CU_i·p/1e6)`, `p = min(p75, cap)`; worst uses `cap`.
- **Per claim.** `C_exp = T_exp·σ·λ + mean(A)·ceil(1.3M·p/1e6) + Σ_nonadvance ceil(CU_i·p/1e6)`
  (+ starter share); `C_worst` likewise at `T_worst` and `cap`.
- **Claims per day.** `epochsPerDay = min(96, 86400 / max(900, mean start gap of the last K finished epochs))`;
  `n_d = 0 | epochsPerDay | min(N, epochsPerDay)` for paused / every_epoch / N.
- **Per day.** `n_d · C`.
- **Share forfeited (C8).** `1 − n_d / epochsPerDay` (every_epoch → 0, paused → 1). Same value
  as `computeSavedFraction`.
- **Reward (mainnet-beta only; null on devnet).** `B = epochBudget >> era` (0 from era 76),
  `R = floor(B / max(1, Ĉ))` Core base units per claim, `n_d·R` per day.
  `Ĉ` = mean over the last K (8) finished epochs of `count + (minedByUs ? 0 : 1)`.
- **Gas in Core units (only with a price, mainnet-beta).** `G = ceil(C · 10^decimals / lamportsPerWholeToken)`.
- **Rent.** `H = 15,036,800` measured (sum of rent-exempt minima of commitment, verification,
  claim); `holdSeconds = workWindow + proofWindow − sequentialWorkSeconds − seedFinalitySeconds + 30`
  (≈ 2,580 s devnet); `peak = H · min(3, ceil(holdSeconds / max(86400/n_d, 900)))`.
- **One-off.** ATA rent (165-byte token account, 2,039,280 lamports) only if missing.

Devnet today (p = 0): legacy 330,000 lamports/claim, 31,680,000/day at 96 (0.0317 SOL);
batched **model** ≈ 286,000/claim (57.2 txs), ≈ 0.0275 SOL/day at 96, ≈ 0.0069 at 24;
batched **measured** (devnet miners 01-05, 2026-10-27 4:44 PM ET, epochs 375-378, `3e15e3a`;
canary memo `r:~/crypto-ops/claim-gas/memos/claim-batch-canary-20261027.md`): 57-58 txs per claim
(59 with the cleanup fallback), **about 287,500 lamports a claim at the 57.5-tx estimate, about
0.0276 SOL/day per miner at 96 claims**. Use 57.5 txs for estimates; `claim-cost.ts` still computes
the model (57.2 mean) from the planner DP.
Cost and reward per claim do not depend on N; N changes total spend and compute only.

### 2.3 Data sources

| Input | Source |
|---|---|
| Proof bytes, steps, envelope | IDL via `native-constants.ts:13-19` |
| Advance distribution | `advance-planner.ts` (`primalityWork`, `MEASURED_COST_MODEL`, `PRIMALITY_ROUNDS`, `EXPONENT_BITS`, legacy step sizes) |
| `λ` | `getFeeForMessage` of a 1-signer zero-priority message (as `worker.ts:281-290`) |
| p75, cap | `getRecentPrioritizationFees(writable)` (`transactions.ts:265-270`); `budget.maximumPriorityMicroLamports` |
| CU limits | advance `NATIVE_PROOF_STEP_COMPUTE_UNITS`; non-advance from journals once `submitInstructions` records the limit, else 1.4M upper bound |
| Budget, era, seeded_count, decimals, latest_epoch | `nativeCurrency` account (`state/native.rs:22-46`) |
| count, start_time, proof_deadline | `nativeEpoch` PDAs for the last K..4K numbers (`state/native.rs:49-66`) |
| Rent | `getMinimumBalanceForRentExemption(program.account.X.size)` (`native-client.ts:1014-1022`) |
| ATA exists | `getAccountInfo(ATA)` |
| Price | `PriceSource`; devnet none; **mainnet-beta reserved for G, no default** |
| Schedule | server schedule record (§1.1) and worker state `cadence` |

### 2.4 Claimant count

Only finished epochs (proof deadline passed) are averaged, never the live epoch's partial count.
None found → `claimantsSource: "none"`, Ĉ = 1, `CLAIMANTS_UNKNOWN` (mainnet-beta).

### 2.5 Caching

Txs: per process and model; rent: per program hash, rate 24 h; λ: 1 h; p75: 60 s (UI ≥ 30 s);
currency: 300 s or a new epoch; trailing counts: each epoch close; ATA: until it exists;
price: the source's `asOfMs`, stale after 15 min → null; schedule record: each worker round
(server), cached copy for fallback.

### 2.6 Warnings (advisory; `blocking: false` on every warning)

- `UNPRICED` (info): devnet always ("gas only, no value"); mainnet-beta when no price is set. No
  reward comparison is computed without a price.
- `REWARD_BELOW_GAS` (warn, mainnet-beta, price set): `G_exp > R`, both in Core base units.
- `REWARD_BELOW_GAS_AT_CAP` (info, mainnet-beta, price set): `G_exp ≤ R < G_worst`.
- `NO_REWARD` (warn, mainnet-beta): `B = 0`.
- `CLAIMANTS_UNKNOWN` (info, mainnet-beta).
- `PRIORITY_CAPPED` (info): `p75 > cap`.
- `ATA_ONE_OFF` (info): first collection creates the token account.

## 3. Edge cases

1. **Claimant count before close**: trailing mean (§2.4).
2. **Priority 0 on devnet**: cap `"0"` → `p = 0`; `PRIORITY_CAPPED` when p75 > 0.
3. **ATA one-off**: `oneOffLamports`, never amortized.
4. **Mid-day change (replaces rev 1)**: a new N (raised or lowered), a switch to or from
   `every_epoch`, or a new phase applies from the next round boundary of the new grid; nothing
   is claimed between the change and that boundary; within the chain day spanning the change
   the per-day cap counts claims already made, so the day never exceeds the new N (if it already
   did, no further claim that chain day). Zero extra claims. Open journeys finish.
5. **Pause**: immediate; open journeys finish (collect, cleanup); resume applies from the next round.
6. **Epoch starter**: +2 txs and the epoch account's rent (refunded at retirement); expected
   case uses the journal fraction of our journeys that sent `epoch-start:*`.
7. **Cleanup fallback**: 3 closes instead of 1, worst case only.
8. **Epochs slower than 900 s**: `epochsPerDay < 96`; every_epoch still forfeits 0.
9. **Era boundary**: budget halves every 3,500 seeded epochs.
10. **Server unreachable**: the last verified server record (`server-cached`); never an unverified
    one, and never a voided one (revoked helper → `none`, F5).
11. **Mainnet-beta**: no schedule is applied (F1); the worker runs `every_epoch` and reports
    `cadence_refused` / `cluster_blocked` once.
11. **Helper quota**: §6.

## 4. Acceptance tests

Implemented in `solana/tests/claim-cost.test.ts` (run on miner-06, node 22.23 + tsx:
`claim-cost` + `advance-planner` + `docs-sync` 30/30 pass, `tsc --noEmit` clean on the full tree) are marked ✅; the rest are lane work.

1. ✅ Setting values: `every_epoch`, `paused`, 1..95 are valid values on every network; `96` →
   `every_epoch`; `"0"`, `"97"`, `"01"`, floats, empty refused. (Lane, F1: a devnet worker with a
   verified `paused` or `24` record applies it; a `mainnet-beta` worker refuses to apply any record,
   self- or helper-signed, logs `cluster_blocked` and runs `every_epoch`.)
2. ✅ Schedule: N ∈ {1, 2, 4, 7, 24, 48, 95} over 4 days of 900..960 s epochs: ≤ N per chain day,
   identical runs identical. Distinct recipients get distinct phases.
3. ✅ N change 4→24, 24→4, 1→95, 48→2: no claim between the change and the next round; claims
   after the change in the spanning chain day ≤ max(0, N' − used): **0 extra**.
4. ✅ Phase change: no claim before the next round of the new grid; every new-grid chain day ≤ N.
5. ✅ Quote boundaries: `nextChainDayBoundary` ≡ φ (mod 86,400), `roundBoundariesThisChainDay`
   has `grid` entries starting at the chain day start, `now < nextRoundBoundary ≤ nextChainDayBoundary`.
6. ✅ Golden (devnet, p = 0): legacy `T = 66`, 330,000/claim, 31,680,000/day at every_epoch,
   **shareForfeited 0** (also 0 at measured 90 epochs/day), N = 24 → 7,920,000/day and
   shareForfeited 0.75; paused → 0; reward fields null; `UNPRICED`. Priority 5,000 capped at
   1,000 → `+56·1,300 + 10·1,400` and `PRIORITY_CAPPED`. `mainnet-beta` without price: reward
   125,000,000 base units (1e9/8), `UNPRICED`, no `REWARD_BELOW_GAS*`; with price 1,000
   lamports/Core: `REWARD_BELOW_GAS`, `blocking: false`.
7. ✅ Planner: legacy advance = IDL 56; batched DP mean within 0.3 of a 400-sample `planAdvance`
   Monte Carlo, DP max ≥ every sample and ≤ the all-ones plan.
8. ✅ Pause stops new work immediately; record `revision`s apply monotonically (equal or lower ignored).
   ✅ Signed text: `parseSignedClaimsPerDay` refuses `"96"`, `"0"`, `"01"`, `"97"` (N-d); revisions
   are checked u64 bigints: `2^64−1` parses, `2^64` and non-canonical forms are refused, values above
   2^53 stay exact, `nextRevision(2^64−1)` throws (N-c).
9. Lane: skipping does nothing (no miner spawn, no send, no journey dir); `cadence-wait` race.
10. Lane: server record verification, rollback refusal, `server-cached` on outage, `none` without a
    record, `local` only without `cadenceApi` (and never from browser storage), `cadenceSource` in status. Security cases: derived revision ≠ JSON revision →
    refused (F2); persisted revision survives a state restore (F2); helper PDA closed → voided →
    `none`, not `server-cached` (F5); expired helper's record still applied (F5); small-order
    `A`/`R`, `S ≥ L` and non-ASCII messages refused by the noble `zip215: false` verifier (F6, N2);
    no code path signs anything but `signCadence` output (F7). Sign-off nits (required): a
    **mixed message** (devnet genesis with the mainnet `Network:` label, or the reverse) is
    rejected by the server **and** the worker, failing closed with `wrong_cluster`; `signCadence`
    has no network parameter and reads one per-cluster constant row; a record signed by the
    reader's own non-recipient in-page key with no live PDA is refused (N-e); a PDA-check RPC
    failure keeps the last good record, unvoided (N-e); the server refuses to start with a
    `mainnet-beta` config, and a `mainnet-beta` browser runs `every_epoch` read-only, not F0 (N-a);
    the three verifiers pass one shared edge-case test-vector file (N-f). Pin conditions: every
    verify call passes `{zip215: false}` and a test shows the library default (`{}` /
    `{zip215: undefined}`) would accept the strict-reject vectors (C1); the `R` = identity,
    `S = k·a` vector is refused by our explicit small-order-`R` reject (C2); no non-noble verifier
    in any cadence path (C3); verification uses `verifyAsync` or a configured `hashes.sha512` (C4).
11. Lane: devnet read-only integration of `loadClaimCostInputs` (λ 5,000, p 0, rent 15,036,800,
    B 1e9) with an RPC spy proving no send; never miner-09; not miner-01 during the canary.
12. Lane: after the miner-01 batched canary, planner mean within ±2 of the measured count.
    Measured 2026-10-27 (miners 01-05, epochs 375-378): 57-58 per claim vs model mean 57.2, within ±2.
13. Lane: helper quota gate (§6).

## 5. Lane ticket

```
Lane: crypto/claim-cadence-20261027  (collective lane, coremine)
Base: origin/crypto/claim-batch-advance-20261027 (pushed, 3e15e3a); start from
      crypto/claim-cadence-design-20261027, which already merges it and carries claim-cost.ts.
Landing target: crypto/claim-batch-advance-20261027 or the integration branch Line names.
      NOT main. No PR to main, no deploy, no program upgrade, no transactions from tests.
Spec: docs/claim-cadence-design.md (rev 2) on crypto/claim-cadence-design-20261027.
      Schedule-record endpoint: API sketch on crypto/cadence-api-sketch-20261027.
Scope (client only; no Rust, IDL or artifact change):
  1. worker.ts: cadenceApi URL; fetch + verify the server schedule record; cached last verified
     server record (server-cached); cadenceSource server | server-cached | none | local; cadence gate before a journey opens; persisted
     state.cadence (setting, phase, revision, effectiveFrom, lastWorkedStart, workedStarts); helper quota
     gate; status fields of §1.4; read-only `quote` action.
  2. stepNativeEpochV1/openNativeMiningV1: optional admitEpoch -> cadence-wait.
  3. A ClaimCostReader on NativeRpc + Program for loadClaimCostInputs.
  4. transactions.ts: journal the chosen computeUnitLimit (no behavior change).
  5. Tests §4.9-4.13 on top of the existing claim-cost tests.
Rules: setting applied on devnet only; mainnet-beta writes/applies hard-blocked until Security
  clears MT-114 (F1); default every_epoch; mainnet-beta price source reserved for G
  (leave null); never miner-09; do not touch miner-01 or the batch branch during its canary;
  no keys printed or committed; builds/tests on miner-06; r is control plane only.
Done: tests green, diff limited to solana/client, solana/tests, docs; report SHA and a devnet
  quote (λ, p, rent, B, Ĉ, T).
```

## 6. Helper `max_claims` mapping

What it is: `register_helper(helper, expires, max_claims)` (`instructions/helper.rs:35-65`,
`lib.rs:131-138`) is the recipient's signed authorization for a separate fee payer (the browser's
in-page mining key, a relayer). Record `NativeHelper { expires, max_claims, used }`
(`state/native.rs:82-91`).

- `max_claims` is a **lifetime quota for the record, not per day**. `used` goes up by one on
  every `begin_native_proof` by the helper (`helper.rs:107-125`, called at `native.rs:550`),
  whether or not the claim is later admitted or collected. At `used == max_claims`, `begin`
  fails with `HelperQuotaExhausted` (`lib.rs:386`).
- `expires` ≤ 30 days ahead (`helper.rs:33, 48-55`); `admit` checks it again
  (`admission.rs:92` → `check_helper`, `HelperExpired`). The tool allows 1..29 days, default 29,
  and `max_claims` default 100,000 (`tools/register-helper.ts:42-48`).
- Registering again replaces the terms and resets `used` to 0 (`helper.rs:56-63`). The
  recipient pays the record's rent and gets it back with `revoke_helper`.
- Payer = recipient needs no record (`helper.rs:82-84`), so a self-paying miner ignores all of this.

Mapping to `claimsPerDay`:
- Rule: `max_claims ≥ ceil(N_max × days × 1.1)`, registration at most 30 days (same text in the API
  sketch §9). Underlying requirement: `max_claims ≥ n_d × days_until_expires + margin`, with `n_d` = 96 for every_epoch.
  Recommended value: `ceil(N_max × days × 1.1)` where `N_max` is the highest N the user may pick
  during the record's life (96 if every_epoch is allowed). For 29 days: every_epoch 3,063;
  N = 24 → 766; N = 4 → 128; N = 1 → 32. The tool default 100,000 covers any N for 30 days.
- Raising N mid-record does not change the record; if the remaining quota
  `(max_claims − used)` is below `n_d × days left`, the quote should show when the quota runs out
  (`(max_claims − used) / n_d` days) and the user re-registers.
- The worker's cadence gate must also skip (no commit, no squarings) when `used ≥ max_claims`
  or `expires < epoch.proof_deadline`, because the commit tx comes **before** `begin` and would
  otherwise be paid for nothing.
- The register transaction is paid by the recipient (1 tx, 5,000 lamports + record rent,
  refundable), once per registration, not per claim.

Validation for Security (needs-validation item): `helper.rs` and its callers diffed between
`03bfe178` (what Security reviewed) and `1248a9e8` (this base) in a clone on miner-06.
`register_helper`, `revoke_helper`, their account constraints (`init_if_needed`, payer = recipient;
`close = recipient`), `MAXIMUM_HELPER_SECONDS` and the expiry rule (`expires > now`) are byte-identical.
The only change splits the old `require_helper(.., count)` into `check_helper` (terms and expiry, no
quota) and `require_helper` (check, then `used += 1`), and moves the admission-time check into
`admit` itself (`Authority::Gift { helper }`, `admission.rs`); the quota is still taken only at `begin`
(`native.rs:550`). Revoke closes the PDA in both. No semantic difference for register or revoke.
The other changes in `03bfe178..1248a9e8`, the `verifier.rs` phase renumbering and the program-id
change, are out of scope here and **not reviewed by Security**.

## 7. Reconciling 66 transactions with the older 97

The 97 comes from Line's mining tickets (`~/.cache/edge-design/line/interim-cto-20261027/
mining-tickets-20261027.md:10`, ticket 2: "about 97 transactions per epoch"), written from the
pre-2026-10-27 verifier with **89** advance steps (`docs/walkthrough.md:720-724`,
`docs/native-solana.md:115-118`). Line by line:

| Item | Old (89 steps) | Legacy now (56 steps) | Batched now | Notes |
|---|---:|---:|---:|---|
| commit | 1 | 1 | 1 | every path |
| begin | 1 | 1 | 1 | |
| uploads (1,168 B in 256 B writes) | 5 | 5 | 5 | unchanged; not a batching difference |
| advance | 89 | 56 | 34..50 (mean 47.2) | 89 → 56 is the Straus combined chain (`docs/native-claim-gas.md:7-10`); batching is `CLAIM_ADVANCE_MODE` |
| admit | 1 | 1 | 1 | |
| **commit → admit** | **97** | **64** | **≈55** | **the "97"** |
| collect | 1 | 1 | 1 | creates the ATA inside the same tx when missing (no extra tx) |
| **through collect** | 98 | 65 | ≈56 | `native-solana.md:117` measured 98 |
| cleanup | 3 (separate closes) | 1 (atomic) | 1 | 3 when a validator refuses the atomic cleanup (`native-constants.ts:22-25`); +2 worst case |
| **claim, steady state** | 101 | **66** | **≈57** | `native-solana.md:118` measured 101 |
| start + seed epoch | 2 | 2 | 2 | only when this payer starts the epoch (`walkthrough.md:723`: 103); `starterExtra` |
| register_helper | — | 1 per registration | 1 per registration | helper path only, paid by the recipient, amortized over `max_claims` |

Which applies: **66 (legacy) / ≈57.5 (batched, measured 57-58; model 57.2)** is the per-claim steady state for every payer
path (self-paying or helper; the helper adds no per-claim tx, `docs/native-claim-gas.md`
"Relayer"). Add 2 when the miner starts the epoch, 2 when cleanup falls back to three closes,
and 1 per helper registration. **97** was commit-through-admit under the retired 89-step
verifier, and should be replaced by 64 (legacy) or about 55 (batched) wherever it is quoted;
the Design spec's "about 100 transactions per claim today" (89-step era) is likewise superseded.
