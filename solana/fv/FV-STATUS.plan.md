
## Plan: where vest-with-mining lands in the mainnet program (G, 2026-10-27 11:44 ET)

G's decision: on **mainnet** the 50% team allocation vests gradually as public mining happens and is
**not minted at token creation**. Devnet CMR3 is unchanged (in-place upgrade keeps the pre-minted team
half). Final percentages, recipient list and the on/off decision for mainnet stay G's; every such value
below is a **placeholder**.

### What r3 does today (read from `fc02629`)

* `create_currency_v3` CPIs the Gate's `initialize_airdrop_v3(genesis, root)`; the root is a single
  Merkle leaf paying the team wallet `airdrop_ceiling` (r3 sets it equal to `mined_lifetime`).
* `claim_native_airdrop` -> Gate `claim_airdrop_v3` / `issue_claim_v3` mints the **whole** ceiling to the
  team wallet at once (`tests/team_allocation.rs`: "the team claims exactly the ceiling once right after
  creation"). That is the pre-mint Bend's receipt flags (6 expected mismatches).
* `mint_mined` mints public rewards bounded by the clock ceiling and `mined_lifetime`; the mint authority
  is the supply PDA `["native-supply", currency]`.

### Design: pull-based vesting in the Gate, no per-claim cost

1. **Feature flag.** Cargo feature `mainnet-vesting` on `coremine-token-gate` and `solana`, off by
   default. The devnet deploy branch never enables it; mainnet builds a fresh program id with it on.
   The prototype of the rule is `solana/fv/src/vesting.rs` (`Rule::VestWithMining`, `ACTIVE_RULE`).
2. **Remove from the genesis / init path (under the flag):**
   * `create_currency_v3`: drop the `airdrop_root` argument, the `InitializeAirdropV3` CPI and the
     `airdrop` account; add an `initialize_team_vest` CPI instead. Creation must leave
     `mint.supply() == 0`.
   * `claim_native_airdrop`, `claim_airdrop_v3` and the staged-proof instructions
     (`begin_airdrop_proof_v3`, `append_airdrop_proof_v3`, `claim_staged_airdrop_v3`,
     `close_airdrop_proof_v3`): compile out, or return a new `AirdropDisabled` error, so no instruction can
     mint team coins at creation. `NativeAirdropV3` / `NativeAirdropClaimV3` become unused.
   * Replace the team test "claims the whole ceiling at creation" with "creation mints 0; claim of 1 at
     mined 0 is refused".
3. **Accounts / PDAs.**
   * New account `NativeTeamVest`, PDA seeds `["native-team-vest", supply]` (a separate account type, as
     r3 did for the airdrop, so every `NativeSupply` byte and discriminator is unchanged). Fields:
     `currency, supply, mint, team_alloc` (= `airdrop_ceiling`; creation requires it to equal
     `mined_lifetime`, Bend's `TeamNotPublic` refusal), `team_vested_total: u64` (the `claimed` of Bend's
     model, starts 0), `recipients_commitment: [u8;32]` (PLACEHOLDER: hash of the team recipients and
     their basis-point shares, provisional kept share 20-40% per Bend, G decides), `bump`.
   * No new mint authority: the supply PDA still signs every mint.
4. **Where the team share accrues: nowhere, it is derived.** `mint_mined` already increments
   `supply.mined_total` on every reward, so the vested cap
   `floor(mined_total * team_alloc / mined_lifetime)` (= `mined_total` when team == public) is a pure
   function of an existing counter. A miner's claim gains **no** extra account, CPI or compute, which
   matters for the 68-tx claim-gas budget. Rejected alternative: minting the team delta alongside each
   reward (an extra `mint_to` CPI and a hot writable account on every claim, plus per-claim rounding).
5. **New Gate instruction `claim_team_vest(amount)`** (pull; anyone may pay, coins go only to the ATA of
   the committed recipient). It requires `team_vested_total + amount <= cap` (else `OverClaim`), checks
   `mint.supply() == mined_total + team_vested_total` before and the exact `+amount` on mint and
   destination after (the same conservation pattern as `issue_claim_v3`), then
   `team_vested_total += amount`. Per-supporter splits use Bend's rule (floor per supporter, remainder to
   the kept share): prototype `vesting::split`.
6. **How `team minted <= 50% of total minted` is enforced at all times.** Only two instructions can
   mint. `mint_mined` raises `mined_total` (the cap only grows). `claim_team_vest` can raise
   `team_vested_total` only up to the cap, i.e. up to `mined_total`. So `team_vested_total <= mined_total`
   is inductive, hence `2 * team <= team + mined = total minted`, and `mined + team <= P + T`. Defence in
   depth on chain: the explicit `require!(2 * team_after <= mined_total + team_after)` and the
   mint-supply equality. Proved on the prototype state machine by Kani
   (`team_never_exceeds_half_of_total_minted_inductive`, `claim_beyond_vested_is_refused`,
   `full_vesting_equals_team_allocation`) and replayed on Bend's stages by
   `state_machine_replays_bend_stages_with_the_invariant_at_every_step`. If G ever picks team != public
   the invariant generalises to `team * P <= mined * T` (the formula is already general).
7. **Rounding.** Floor everywhere; at `mined_total == mined_lifetime` the cap is exactly `team_alloc`, so
   nothing is lost.
8. **Not decided here (G / Security):** the recipient list and shares, the kept-share range, who may call
   `claim_team_vest`, upgrade-authority revocation, mainnet deploy, whether EDGE and the pool need the
   team's circulating share to start at zero (on devnet the team wallet holds ~95% of circulating Core).

**Status: prototype only.** The rule, the invariant proofs and the Bend differential exist in the FV
crate. Nothing is wired into `token-gate` or `solana` yet, and nothing here touches the devnet deploy
branch. Wiring is a separate mainnet-only change after G confirms the placeholders.

## Bend differential (receipt 35d6a5c)

Reference: `happybigmtn/bendgames`, branch `coremine-economy`, commit `35d6a5c` ("Add the vesting and
emission differential receipt"), receipt `economy/receipts/receipt-vesting-2026-10-27.json`
(schema `vestdiff-receipt/1`; model spec at `68a9c3c`). Found and read; vectors copied verbatim into
`vectors/bend-35d6a5c/` (pinned by `SHA256SUMS`). The `coremine-rewards` branch (`b18e8ae`, the reward
split) is a different model and is not used here.

77 cases = 68 emission + 9 team allocation (3 specs x zero / mid / end stage). A case matches when this
crate's output equals Bend's.

| Rule | match | mismatch |
|---|---|---|
| **Before**: r3, team half minted at creation (`Rule::MintAtCreation`, default build) | **71 / 77** | **6**: `small-5-2-zero`, `small-5-2-mid`, `small-3-3-zero`, `small-3-3-mid`, `small-1-4-zero`, `small-1-4-mid` (team balance 16/12/4 vs Bend's 0/10, 0/6, 0/2) |
| **After**: vest with mining (`Rule::VestWithMining`, `--features mainnet-vesting`) | **77 / 77** | **0** |

The 71 are the same under both rules (68 emission + the three `end` stages, where both rules reach the
full team total). Under the vesting rule the whole Bend line is compared, not only the balance:
`claimable`, per-supporter `vested_shares` and `kept_vested`. The "before" column also reproduces the
r3 binary's recorded `r3_team` for every case. Tests: `tests/vesting_differential.rs` (7 tests).
Caveat: the emission side compares this crate's port of `emission.rs` (hash-pinned by the drift check)
with Bend's output; Bend vs the executed r3 binary is the receipt's own result (68 / 68).
