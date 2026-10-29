# AUD-011: completed card-game wager results

Status: implementation guidance only, prepared by a read-only source/fixture review on 2026-10-12. No source, existing ledger, or candidate was changed; no Cargo or packaged checks were run for this plan. The proposed layouts, result panel and effects are terminal-design decisions, not newly captured Evolution behavior. Capture/specification closure and PaperRNG/economics remain separate.

The smallest fix is to render the **already retained latest settlements**, bind them to a persisted successful-settlement identity and balance, and distinguish that completed book from the editable next book. Do not reconstruct completed wagers from the now-empty current book, and do not recalculate their payouts in the presenter.

## Existing state and exact mutation points

| Pack/core | Completed rows that already persist | Editable book / repeat snapshot | Settlement commit |
|---|---|---|---|
| Standard Baccarat | `rules::Settlement { bet, stake, gross, net, push }`, in each `Table.settlements` | `Table.stakes` / `last_stakes` | `Table::settle(Hand)`, rules.rs:367; `App::finish`, app.rs:209 |
| Lightning / Golden Wealth | shared `boosted_baccarat::rules::Settlement { bet, stake, fee, multiplier, gross, net, push }`, in `Table.settlements` | `Table.book` / `last_book` | shared `Table::settle(Round)`, rules.rs:427; shared `App::finish`, app.rs:341 |
| Dragon Tiger | `rules::Settlement { bet, stake, gross, net, half_return }`, in `Table.settlements` | `Table.book` / `last_book` | `Table::settle(Round)`, rules.rs:269; `App::finish`, app.rs:252 |

All three successful commits calculate rows, credit their summed gross, clear the live book/undo history, append a public completed hand, and increment their round counter. Placement, remove, clear, double, repeat and undo do not clear these completed rows. Boosted and Dragon settlement validation occurs before these mutations. Their failed settlement keeps the pending hand; a failed boosted cap allocation must not produce a new completed display or result animation.

The current Baccarat header at ui.rs:43, boosted header/board at ui.rs:40/152, and Dragon header/board at ui.rs:41/105 show aggregate returned/net alongside zero live stakes. This is the visible attribution gap. Standard Baccarat has ten targets, nine in commission mode; boosted has five; Dragon has four. Iterate the completed rows actually present, not every enabled target with an invented zero-stake result.

## Minimum additional persisted state

Add `completed: Option<CompletedMeta>` to each owning `Table`, initialized to `None`. Reuse one small metadata type if convenient:

```rust
struct CompletedMeta {
    sequence: u64,             // local successful-completion generation
    round_number: u64,         // the counter after this successful settlement
    balance_after_cents: i64,  // balance immediately after credit
}
```

The existing settlement vector remains the canonical row storage; do not duplicate it in App. Set metadata in the same successful commit as the rows, with sequence incremented from its previous value, round number after increment, and the actual post-credit balance. Publish an empty completed book for a free hand with the label `FREE HAND · no wagers`, rather than leaving the previous hand's monetary result attached to a new outcome. `None` means no completed hand yet, distinct from an empty successful free hand.

Standard Baccarat owns twelve `Table`s: derive the table letter from `App.table_index` and commission mode from that owning table. Keep metadata per table. `sync_balance()` copies the shared live bankroll to other tables after edits/settlement; it must **not** rewrite their historical completed balances. `Table::shuffle()` currently resets `round_number` and clears `history` but leaves `settlements`; retain the captured completion counter in metadata and keep the local sequence monotonic through that reset. Label the old record `Last completed` rather than deriving its identity from a new shoe's live counter. The sequence distinguishes successive records even when shoe hand numbers repeat; it is a local display identity, not an asserted Evolution round ID.

For replay, retain the already initialized counters: ordinary standard witness completes R8, Lightning witnesses R23/R24/R25, Golden mixed R19, Dragon witnesses R11/R12. No private pending hand or pending multiplier can populate completed state. On the next deal, keep the previous completed record explicitly labeled with its own number until the next successful commit replaces it. New cards and their pending round label remain independent.

Only the most recent completed book per table/session is needed for AUD-011. A full result-history database, receipt serialization change, and a cross-game rules trait are unnecessary.

## Shared presentation projection, typed accounting

Use a small display-only row projection, owned by presentation or a narrowly scoped result renderer. It can contain a label, principal, upfront fee, gross, net, explicit result kind, and optional matched multiplier. The owning pack adapts its existing typed row. This projection never calculates payouts or validates eligibility.

| Source row | Fee displayed | Result kind (check flags first) | Important detail |
|---|---:|---|---|
| Standard | `0`, labeled **upfront fee** | `push` => RETURN; otherwise positive gross => WIN; zero gross => LOSS | Commission is already embedded in `gross`/`net`; do not subtract 5% again or invent a debited fee. No-commission Banker six remains its own existing payout. Bonus natural-tie returns also use `push`. |
| Boosted | exact `s.fee` | `push` => RETURN; otherwise positive gross => WIN; zero gross => LOSS | RETURN retains the fee and can have negative net. Banker's captured 95% principal return is already in gross. `multiplier` on a losing leg is a matched potential, not paid profit. |
| Dragon | `0`, labeled **upfront fee** | `half_return` => HALF RETURN; otherwise positive gross => WIN; zero gross => LOSS | HALF RETURN is a partial loss, not a push or a zero-net return. |

Do not classify using `net >= 0`, and do not show `multiplier × stake` as an extra credit. Lightning and Golden share this presenter because they already use the shared core, but their independently sourced `RULES` and fixture provenance remain distinct. Golden still requires five selected identities and excludes 4×; Lightning permits one through five and includes 4×. The result display does not expand either pack's verified coverage.

## Layout and keyboard behavior

### 132 × 40

Preserve the current header, cards, chips and command grammar. Give the existing middle/board region two columns: an editable **NEXT BOOK** and an immutable **LAST COMPLETED · Rn**. The completed column shows one row per actual wager with `Target | Result | Stake | Fee | Returned | Net`; a selected-row detail can include matched multiplier. Totals use the same columns, followed by `Balance after Rn`. At 132 columns, a roughly 66-column result pane accommodates ordinary amounts; calculate column widths and switch to the detail layout below for a wider amount, rather than truncate money.

Standard's middle region is 19 rows at this size, enough for all ten completed rows plus heading/totals. Its current 33% table-list pane can become the completed pane after a result; `t` still opens the existing six-table selector, and the header still identifies the selected table/mode. Increase this pane to approximately half width; before the first result it can keep the existing table list. This changes only presentation, not table participation or coordinator behavior. Boosted's board region is 19 rows and Dragon's is 24; both can show current and completed panels without stealing public-card space.

Example Lightning completed R24 (the five-target 8× witness):

```text
LAST COMPLETED · R24
Target       Result  Stake  Fee   Returned    Net
Player       LOSS    $1.00  $.20     $0.00  -$1.20
Banker       WIN     $1.00  $.20     $8.95  +$7.75
Tie          LOSS    $1.00  $.20     $0.00  -$1.20
Player Pair  LOSS    $1.00  $.20     $0.00  -$1.20
Banker Pair  LOSS    $1.00  $.20     $0.00  -$1.20
TOTAL               $5.00 $1.00     $8.95  +$2.95
Balance after R24: $998.90     v details
```

Use the repository money formatter; the abbreviated fee notation above is illustrative, not a replacement formatter. Include a sign on net, including losses; outcome words must remain readable without color.

### 64 × 22

Do not append rows outside the existing constraints: boosted's board has only five rows and standard's middle only five. Show a compact **last** result beside the live stake on each visible target row, replacing the verbose payout-ratio suffix after a completed hand. For example `b Banker $0.00 placed | LAST WIN $8.95 +$7.75`. Label the record in the existing header aggregate line (`Last R24 · Returned … · Net …`), and retain an explicit `v results` command in the footer. The five boosted targets and four Dragon targets fit; standard keeps its current focus-following target viewport. Render a missing completed target as `—`, not LOSS.

For standard at compact width, use the whole middle region for this board instead of the current 67%/33% betting/table split; its existing t table popup retains table access. Otherwise the example receipt suffix would be clipped in the current approximately 42-cell betting pane.

This compact board is a summary; it must not claim to show the complete principal/fee attribution. `v` opens the read-only complete-book overlay at both sizes. At 64×22, an opaque 62×20 panel leaves 60×18 inner cells. Use one heading row, up to ten target rows, one totals row, two reconciliation lines, two focused-detail lines and one command line. That is 17 inner rows for the largest roster. The focused detail shows exact stake, upfront fee, gross, net and (boosted only) matched multiplier without clipping. If money columns do not fit, use target/result/gross/net in the table and put exact principal/fee on the focused detail lines. Scroll only if a future larger roster requires it; no sideways scrolling or ellipsized money.

`v` is unused in all three current base key maps. Open it only while idle for this minimal patch; while busy it has no action, and the old completed summary remains labeled on the board. No new mid-deal clock-pause contract is needed. While open: Up/Down select an existing completed row, Home/End jump, Esc or v close; Enter is informational/no-op, and bet/chip/clear/undo/repeat/deal inputs do not reach the book. Keep normal root F1/F3 routing and q/Ctrl-C behavior. Returning to play restores the previous live bet focus and chip. Do not feed result navigation into a bet `KeyboardMenu` whose Enter would transact. Reuse `panel`, `money`, palette and existing modal geometry/opaque-clear conventions instead.

## Result motion

Trigger targeted result emphasis from the successful-completion generation, not from each render, from a payout formula, or from the currently selected editable bet. Emphasize the completed WIN, RETURN and HALF RETURN rows and mute LOSS rows; keep result text and exact amounts after the effect ends. At compact size the cue may target the corresponding last-result cells. A short row fade/pulse is a declared terminal translation of payout feedback; no captured winner-chip collection timing is established by this plan. Any later chip-collection animation must consume the same completed row identity and must not remove the only readable receipt.

Credit and restored legality remain immediate at `settle`; TachyonFX does not defer or repeat money mutation. Reduced motion shows identical rows without effects. Skip settles once. Resize clears stale rectangles/effects but retains the completed rows and identity. The sibling accepted-chip pulse task owns placement effects; do not reuse its current-book rectangles after the book clears.

## Reconciliation and independent fixture expectations

All sums use integer cents. For standard/Dragon, `row.net = row.gross - row.stake`; for boosted, `row.net = row.gross - row.stake - row.fee`. Display totals by summing those actual rows. For the persisted snapshot, `balance_before_credit = completed.balance_after_cents - total_gross`. This is the account balance immediately before credit, not necessarily the bankroll before placement: standard can have other tables' wagers outstanding. The conditional single-journey equation `initial - principal - upfront_fees + gross = final` applies to the following isolated captures and does not assert cross-table availability.

| Ordinary fixture | Principal / fees | Per-wager result | Gross / net / final balance (cents) |
|---|---|---|---|
| Standard `player-loss-natural-nine` | 100 / 0 | Player LOSS: 0 gross, -100 net | 0 / -100 / 99900 |
| Lightning `mixed-banker-natural-eight` | 500 / 100 | Banker 195 gross, +75 net; four losses -120 each | 195 / -405 / 99595 |
| Lightning `mixed-banker-boost-eight` | 500 / 100 | Banker matched 8×: 895 gross, +775 net; four losses -120 each | 895 / +295 / 99890 |
| Lightning `mixed-banker-losing-lightning` | 500 / 100 | Player matched 12× but LOSS: 0 gross, -120 net; Banker unboosted 195 gross, +75 net | 195 / -405 / 99485 |
| Golden `mixed-banker-golden-three` | 500 / 100 | Banker matched 3×: 395 gross, +275 net; Player matched 2× but LOSS; four losses -120 each | 395 / -205 / 99585 |
| Golden `ordinary-three-target-unmatched` | 500 / 100 | Player stake200/gross0/net-240; Banker stake200/gross390/net+150; Tie stake100/gross0/net-120 | 390 / -210 / 99790 |
| Dragon `mixed-dragon-eight` | 400 / 0 | Dragon 200/+100; three losses 0/-100 | 200 / -200 / 99800 |
| Dragon `mixed-rank-tie-three` | 400 / 0 | Dragon and Tiger each HALF RETURN 50/-50; Tie WIN 1200/+1100; Suited Tie LOSS 0/-100 | 1300 / +900 / 100700 |

Fixtures are in the respective `games/<game-id>/fixtures/` directories. Standard has an ordinary single-wager loss witness, not an ordinary full mixed-book fixture. Its existing host mixed-book journey is a local seeded **synthetic** test: Player100, Banker100, PlayerPair100, PerfectPair50, PlayerBonus50, gross195/net-205/final99795. Keep that provenance explicit. Boosted main-Tie fee retention and pair-scope tests remain synthetic/help-derived; Dragon same-suit Tie overlap remains help-derived, not an ordinary capture closed by a new receipt.

## Meaningful validation additions

Extend existing keyboard journeys rather than merely unit-test a formatter against the same row literals it formats:

1. Drive each ordinary fixture via b/mnemonic/Enter, settle through its public reveal, then inspect the default board and v overlay at **both** sizes. Assert target-associated WIN/LOSS/RETURN amounts, exact totals, completed number, final balance, and no clipped target/amount columns. In the losing-lightning witness explicitly assert the losing Player's 12× match does not appear as a paid boost.
2. After successful settlement, repeat and undo, then place a different next-book target: assert the completed rows/round/balance snapshot remain identical while the live available balance and active stake change. F1 to another session and back must preserve both books. Standard t to another table must show that table's results; an edit or credit there must not overwrite the first table's completed snapshot.
3. Use independent synthetic Tie hands to assert standard RETURN net0, boosted RETURN net-20 for a 100-cent main stake, and ordinary Dragon HALF RETURN net-50. Do not use a generic zero-net-push expectation across packs. For standard no-commission Banker six, assert its existing 150-cent gross for a 100-cent stake, separately from commission 195.
4. During a new pending hand, assert the previous result remains numbered as previous, its row amounts do not change, and no new row contains a pending outcome/multiplier. At successful completion, assert atomic replacement. For a synthetic boosted cap rejection, assert pending stays locked, the previous result/generation/balance is unchanged and no success cue appears.
5. Normal clock completion, skip and reduced motion must produce identical rows, metadata and balances exactly once. Rendering repeatedly, resizing, opening/closing details, and pressing held Enter must not credit again. A free hand produces an explicitly empty completed result with the new identity. A standard shoe reset must not relabel its retained old result using reset live counters.
6. Exercise v/Up/Down/Home/End/Esc and attempted transactional inputs in the overlay; assert zero edits, unchanged selected live bet/chip, and q/F1/F3 remain routed as intended. Include max-allowed stake/high-return synthetic rows to prove exact amounts fit in the detail lines.

Existing test extension anchors: `tests/baccarat.rs::ordinary_player_loss_capture_matches_native_keyboard_journey`, `tests/casino.rs::baccarat_mixed_keyboard_book_survives_switching_and_settles_once`, `tests/lightning_baccarat.rs::ordinary_mixed_capture_replays_each_debit_and_exact_settlement`, `tests/golden_wealth_baccarat.rs::independent_golden_mixed_keyboard_journey_matches_capture`, and `tests/dragon_tiger.rs::independent_four_target_keyboard_books_replay_dragon_and_rank_tie`. Existing money assertions alone do not verify the proposed on-screen attribution.

After focused checks, bind new native assertions and packaged PTY captures to the **new exact candidate**. Include 132×40 ->64×22 ->132×40 with completed results and a different active next book, as well as modal dismissal/repeat/undo. Do not reuse the pre-patch catalog candidate's successful process records as proof of this display.

## Root patch order and limits

1. Add successful-completion metadata at the three Table commits; leave settlement math and policy files unchanged.
2. Add a small shared read-only result renderer and pack-owned projections, plus idle v detail state. No shared betting/state engine is needed.
3. Render clearly separated completed results and next-book amounts, add the command hint, then target effects by completed generation.
4. Extend independent journeys and public-gating/lifecycle tests; run focused/native/packaged checks in the root's serialized validation window.

There is no accounting blocker for the ordinary witnesses. Remaining blockers to stronger parity claims are ordinary standard mixed wins/returns, boosted Tie and pair-win/cap-allocation branches, Dragon Suited-Tie overlap, and captured per-wager payout-motion timing. AUD-011 can gain native display evidence while those capture obligations stay open. The display must not infer production authority, close a sibling variant by resemblance, or turn synthetic rows into observed gameplay.
