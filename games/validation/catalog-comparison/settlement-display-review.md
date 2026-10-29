# AUD-011 independent financial and completed-state review

Review status: **independent financial/lifecycle source review complete for the frozen `audit-results-v1` files below; no blocking financial defect found**. Eight receipt tests and the added post-settlement chip-geometry test were reviewed as source, not executed by this reviewer. Root reports these focused checks pass; its full Cargo/Clippy/build campaign is in progress and packaged admission is separate. This reviewer owns only this document; keyboard/layout review belongs to `shared_design`. No source, existing coverage ledger, Cargo or Git changes were made.

## Independent accounting oracle

All amounts below are integer USD cents. `Fee` means an **upfront debited fee**, not commission withheld from a standard Banker profit. Every listed ordinary fixture has `observation_mode=normal-demo`; new rendering tests must compare row identities with these literals and the captured final balance, rather than deriving their expected payout by calling the implementation's own settlement function.

| Fixture / actual completed hand | Before credit | After credit | Principal | Upfront fee | Gross | Net |
|---|---:|---:|---:|---:|---:|---:|
| Standard `player-loss-natural-nine`, R8 | 99900 | 99900 | 100 | 0 | 0 | -100 |
| Lightning `mixed-banker-natural-eight`, R23 | 99400 | 99595 | 500 | 100 | 195 | -405 |
| Lightning `mixed-banker-boost-eight`, R24 | 98995 | 99890 | 500 | 100 | 895 | +295 |
| Lightning `mixed-banker-losing-lightning`, R25 | 99290 | 99485 | 500 | 100 | 195 | -405 |
| Golden `ordinary-three-target-unmatched`, R18 | 99400 | 99790 | 500 | 100 | 390 | -210 |
| Golden `mixed-banker-golden-three`, R19 | 99190 | 99585 | 500 | 100 | 395 | -205 |
| Dragon `mixed-dragon-eight`, R11 | 99600 | 99800 | 400 | 0 | 200 | -200 |
| Dragon `mixed-rank-tie-three`, R12 | 99400 | 100700 | 400 | 0 | 1300 | +900 |

### Exact visible rows: target / mode / principal / fee / returned gross / net

```text
Standard player-loss-natural-nine:
  Player       LOSS     100    0      0   -100

Lightning mixed-banker-natural-eight:
  Player       LOSS     100   20      0   -120
  Banker       WIN      100   20    195    +75
  Tie          LOSS     100   20      0   -120
  Player Pair  LOSS     100   20      0   -120
  Banker Pair  LOSS     100   20      0   -120

Lightning mixed-banker-boost-eight:
  Player       LOSS     100   20      0   -120
  Banker       WIN      100   20    895   +775
  Tie          LOSS     100   20      0   -120
  Player Pair  LOSS     100   20      0   -120
  Banker Pair  LOSS     100   20      0   -120
  Matched multipliers: Player1, Banker8, Tie8, PlayerPair1, BankerPair8.

Lightning mixed-banker-losing-lightning:
  Player       LOSS     100   20      0   -120
  Banker       WIN      100   20    195    +75
  Tie          LOSS     100   20      0   -120
  Player Pair  LOSS     100   20      0   -120
  Banker Pair  LOSS     100   20      0   -120
  Matched multipliers: Player12, Banker1, Tie12, PlayerPair12, BankerPair1.
  Player12x is a losing matched potential, never a paid win.

Golden ordinary-three-target-unmatched:
  Player       LOSS     200   40      0   -240
  Banker       WIN      200   40    390   +150
  Tie          LOSS     100   20      0   -120
  All actual targets have matched multiplier1; no pair rows were placed.

Golden mixed-banker-golden-three:
  Player       LOSS     100   20      0   -120
  Banker       WIN      100   20    395   +275
  Tie          LOSS     100   20      0   -120
  Player Pair  LOSS     100   20      0   -120
  Banker Pair  LOSS     100   20      0   -120
  Matched multipliers: Player2, Banker3, Tie6, PlayerPair1, BankerPair1.

Dragon mixed-dragon-eight:
  Dragon       WIN      100    0    200   +100
  Tiger        LOSS     100    0      0   -100
  Tie          LOSS     100    0      0   -100
  Suited Tie   LOSS     100    0      0   -100

Dragon mixed-rank-tie-three:
  Dragon       HALF     100    0     50    -50
  Tiger        HALF     100    0     50    -50
  Tie          WIN      100    0   1200  +1100
  Suited Tie   LOSS     100    0      0   -100
```

Source-authority distinctions: these per-row views use independently captured hand/bet/receipt projections plus the already implemented typed settlement model. Where the capture reports aggregate money, a newly passing native per-row test proves the terminal attribution against that hand, not a new source screenshot showing a per-row cash receipt. Matched losing-leg multipliers are informational projections of captured selected/dealt card identities.

### Synthetic/help-derived boundary oracle (not ordinary coverage)

| Scenario | Required result attribution |
|---|---|
| Standard main Tie, Player/Banker/Tie100 each, existing `main_commission_no_commission_and_tie_accounting` | Player RETURN100/net0, Banker RETURN100/net0, Tie WIN900/net800; principal300/fee0/gross1100/net800/final100800. |
| Standard Banker100, winning six | Commission WIN195/net95/upfront fee0; no-commission WIN150/net50/upfront fee0. Do not call commission a second debit. |
| Standard host seeded mixed book | Player100 LOSS0/-100; Banker100 WIN195/+95; PlayerPair100 LOSS0/-100; PerfectPair50 LOSS0/-50; PlayerBonus50 LOSS0/-50. Totals principal400/fee0/gross195/net-205/final99795. This is seeded local play, not an ordinary mixed fixture. |
| Lightning synthetic main Tie, three100-cent targets, selected2× and3× | Player and Banker RETURN100/net-20/fee20 each, not net0; Tie WIN3100/net2980/fee20/matched6×. Principal300/fee60/gross3300/net2940. |
| Golden synthetic main Tie, three100-cent targets, matched2× | Player and Banker RETURN100/net-20/fee20 each; Tie WIN1100/net980/fee20. Principal300/fee60/gross1300/net940. Golden's five-identity policy remains mandatory. |
| Dragon same-rank same-suit | Main HALF RETURN, never RETURN. Suited-Tie/Tie overlap is help-derived and retains its ordinary-capture gap. |
| Free hand in any of these native apps | No monetary rows; explicit no-wagers result, new successful-completion identity, unchanged balance. This is a local lifecycle test unless separately captured. |

Classifier order is semantically necessary: standard/boosted `push` first, Dragon `half_return` first, then positive gross WIN and zero gross LOSS. Negative net does not make a boosted RETURN an ordinary LOSS. For both boosted policies, gross already contains the captured 95% Banker principal return; do not take5% of multiplied profit or apply a second deduction.

## Completed-state invariants to review in root's patch

1. Canonical existing `Table.settlements` remains latest completed row storage. New metadata is initialized absent and published only with a successful settlement; it stores that completion's actual round number and post-credit balance. A generation/sequence used for effects changes exactly once per successful commit, including an empty free hand. Rendering cannot create, mutate or settle the record.
2. Standard `shuffle()` resets live `round_number` and clears `history` while originally retaining `settlements`. The new record must keep a matching row/identity pair: either preserve the completed identity and rows together, or explicitly clear both under a declared lifecycle adaptation. The preferred plan preserves the last completed snapshot. Its generation must not reset or accidentally collide when a shoe hand number repeats.
3. Standard `sync_balance()` copies the shared **current** bankroll across all twelve tables. It must never rewrite `completed.balance_after`, completed round, completed rows or generation on another table. `undo_edit()` restores current bankroll/books only. Selecting A→B→A must show A's own completed result despite a different current bankroll. Commission/no-commission group changes must not coerce the first result's row identities or economics.
4. A free hand cannot pair the newly completed cards/outcome with old monetary rows. The metadata may be present with an empty row vector; render `FREE HAND / no wagers`, zero totals, and that actual balance. An empty completed book differs from no completed hand.
5. Placement/remove/double/clear/repeat/undo and bet/chip focus do not replace the completed record. Repeat snapshots are wager-edit convenience, not historical receipt authority. Starting a new hand keeps the old result clearly marked as old; only the next successful settlement replaces it. Pending private cards, multiplier or winner must not enter completed projections.
6. Boosted invalid round/cap settlement leaves the pending hand locked and the previous completed rows/metadata unchanged. Dragon invalid settlement has the same financial no-mutation requirement. No new success generation/cue is emitted from a failed commit.
7. Totals sum exact displayed wager rows: standard/Dragon net=gross-principal, boosted net=gross-principal-fee. A saved before-credit balance can be derived from saved after-credit minus completed gross. Neither is the **current** bankroll after a next-book edit. A proposed pre-placement opening amount must not be described as an observed global bankroll: standard can have other tables' wagers outstanding.
8. Skip, normal clock completion and reduced motion reach identical row vectors/metadata/balance once. Repeated render/tick/resize, details or global menu must not credit again or renumber old results. Render-triggered effects use completed generation and never the editable bet selection as payout identity.

## Decisive validation scenarios

- For each ordinary fixture above, assert row-associated exact amounts/mode plus totals/final balance after the native keyboard/reveal journey. Then place a different new book and assert the recorded completed balance stays fixed as live funds change. Repeat then undo must leave the record identical.
- Standard: complete A Player100 loss at99900; switch to B and place100 (current shared balance99800), then revisit A. A's last result must still show99900, not99800. After B settles with Banker100 commission gross195, shared current balance becomes99995 while A's receipt remains99900. B's receipt is99995. Use independently specified hands for this synthetic lifecycle test.
- Standard: settle one result, save its generation/round/balance/rows, call `shuffle()`, and inspect. The preserved record must not be relabeled R0. Settle the next free hand: empty rows/new completion generation/round1/same balance, previous wager receipt no longer attributed to those cards.
- Boosted: after a captured result, repeat/place then attempt a synthetic over-cap win. Snapshot completed generation/rows/balance before failed finish. All must remain unchanged while pending remains locked. Do not reuse a cap-only test that never had an earlier completed result.
- Public gating: while a new hand's cards are private, render only old completed rows under old identity; compare paired apps with different hidden next cards and assert identical completed-result cells.
- Exact new candidate: root's focused/native tests and packaged resize/details journey need their own admitted source/input/binary hashes. This read-only oracle does not close AUD-011 or establish full capture/parity/PaperRNG integration.

## Patch review results

Initial preliminary observations, retained for review history (the final frozen-source conclusion follows):

- `results::CompletedMeta::next` carries a monotonic prior generation and snapshots the supplied completed round/balance. All three Table commits invoke it after credit and counter increment. Standard shuffle does not overwrite it. Existing bankroll sync and undo restore paths do not modify metadata.
- Standard/boosted `App::result_rows` project push before positive gross; Dragon projects half return first. Standard/Dragon fees are zero upfront; boosted copies the row fee and retains losing matched-multiplier information. Neither projection recalculates payout or accesses a private pending hand.
- Shared `results::render` sums the projected rows and derives balance-before-credit from immutable post-credit balance minus gross. It labels the saved amount `Balance after Rn`. An empty completed row vector displays `FREE HAND · no wagers`.
- The result-modal input handlers consume inputs before wager handlers, and opening is placed after the busy guard. This means existing ordinary monetary state cannot be edited through the read-only result view; keyboard/layout acceptance remains the sibling reviewer's scope.
- All three App render hooks pass only their owning table's saved metadata and settled row projection into `render_overlay`. Standard includes selected table/commission context. Boosted and Dragon include their own game identity. There is no private-pending-hand path into completed money rows.

No financial defect is identified in these preliminary pieces. A compact boosted board-caption concern was sent to the keyboard/layout reviewer: at64×22 its five-row unbordered board omits the `NEXT BOOK · Last Rn` panel title while the header uses the live/pending round with old aggregate returned/net. This does not change amounts but must not leave the reader attributing old money to the new pending round; visual acceptance belongs to that sibling review.

The compact header concern is resolved in the reviewed snapshot: boosted now renders `Last Rn` from saved metadata on its aggregate line at64×22. Standard and Dragon also caption historical aggregates separately from live funds. This is a financial identity check, not independent visual acceptance.

### Final source review conclusion and exact binding

No blocking financial or completed-state lifecycle defect was found in the source snapshot identified below. Three commits atomically attach saved post-credit balance/counter to their canonical rows, preserve standard per-table history through bankroll sync/undo/shuffle, publish an empty completed free hand, and leave prior receipt state untouched on a fallible boosted/Dragon settlement. Existing row projections preserve RETURN/retained-fee/HALF distinctions without payout recomputation. Default and detail renderers consume completed rows independently of a private pending hand.

Reviewed eight receipt tests in `tests/settled_results.rs`:

- `ordinary_boosted_receipts_show_each_paid_and_losing_leg_with_exact_fees`: exact five-leg Lightning/Golden gross/net/upfront-fee literals match the oracle; losing matched12×/2× information does not become payout. Both motion preferences and both sizes are exercised; repeat/undo retains the snapshot.
- `ordinary_dragon_tie_receipt_distinguishes_half_returns_from_losses`: exact ordinary50/50/1200/0 returns and−50/−50/+1100/−100 nets reconcile to gross1300/final100700, with HALF RETURN distinct from LOSS.
- `standard_receipt_keeps_table_round_balance_across_shared_wallet_and_shuffle`: ordinary A loss receipt99900 survives synthetic B credit/shared live99995 and shuffle; a new empty settlement publishes generation2/round1/balance99995 and removes the old wager attribution. The B/free-hand steps are explicitly synthetic; they are not new ordinary capture closure.
- `largest_standard_roster_and_wide_money_keep_details_and_close_hint_visible`: its roster and large amounts are explicitly synthetic display/lifecycle cases, not claims of legal high-value captured wagers or new source payouts.
- `receipt_preserves_host_menus_and_quit_without_forwarding_transaction_keys`: static review confirms the test exercises read-only/host boundaries without adding financial authority. Detailed keyboard/layout acceptance remains the sibling reviewer’s responsibility.
- `resize_guidance_remains_visible_with_an_open_receipt`: checks below-minimum fallback and restored receipt state for all four client identities. Resize does not create a completed hand or erase the modal state. Visual fallback acceptance remains the sibling reviewer’s scope.
- `returned_principal_keeps_fee_loss_and_failed_cap_keeps_prior_completed_receipt`: synthetic main RETURN rows correctly preserve principal100/fee20/gross100/net−20 in both policies. The test then starts a second private pending hand and asserts previous completed rows/meta unchanged, no public result/first face, and receipt opening remains unavailable while busy. Its later over-cap call is **directly to `Table::settle`**, with an already completed receipt: balance/book/rows/meta/round remain exactly unchanged after rejection. The hand and multiplier selection are independently valid for each policy; profit exceeds the actual cap. It does **not** call `App::finish` with that capped hand or assert pending retention through the App error path.
- `payout_cues_expire_and_do_not_replay_when_revisiting_an_old_table`: synthetic renderer state verifies symbols/amounts remain identical across motion modes, effects decorate only the result row and expire, old owner/generation does not replay, and resize cancellation leaves the exact receipt visible. This is presentation behavior, not ordinary payout-motion timing closure.

The added `tests/boosted_presentation.rs::chips_after_settlement_only_animate_live_amount_in_the_wide_split_board` exercises both independently captured variant fixtures, then adds a new live pair wager after the completed result. It compares normal/reduced rendered money symbols and restricts cue changes to the current amount in the left pane; completed metadata and result rows stay unchanged. Its finance invariants match the required separation between historical receipt and editable next book. The other three tests in that file were read for context; this refresh does not newly claim their execution.

Remaining test limitation: **App-level pending retention after a capped finish is source-reviewed, not exercised by the Table atomicity test.** `boosted_baccarat::App::finish` takes pending, attempts the fallible commit, and restores the same pending round with elapsed set to settlement time on error; no receipt success generation/message is emitted. No blocking source defect was found in that path. A focused App error-path regression could strengthen the evidence later without replacing the passing Table atomicity check. Current new tests do not claim ordinary unmatched-three-target Golden or Dragon non-Tie receipt coverage; their previously passing pack tests remain separate evidence. No test execution or packaged admission was performed by this reviewer.

Source/test SHA256 at this review checkpoint (any changed entry requires a targeted reread before attributing this review to the final candidate):

| Reviewed file | SHA256 |
|---|---|
+| `src/results.rs` | `931bd9810adcf7649a4f1354684675916fad4115e56da0c98398f8cbd6614a88` |
| `src/baccarat/rules.rs` | `711f6a24e9895d52fc102a5d6b3db51be23437d589ff83399bbe8c2ef751e45e` |
| `src/baccarat/app.rs` | `9404b5351f994b0d22ee7fd7cdf79af447f41e079c1cabe257a9306995f71572` |
| `src/baccarat/ui.rs` | `08051b28dfd833685a502cf1ae754b9120ada83b3141ba6ada421de1d9712257` |
| `src/boosted_baccarat/rules.rs` | `b29c405b1de9047d1ac6c2de7c74df960e7b0d5f138a1237a8b433a3399451d6` |
| `src/boosted_baccarat/app.rs` | `af21ed47a560cb18c00ea7d220de503aba6453a7f1ba7ddfa8825437355e8cfa` |
| `src/boosted_baccarat/ui.rs` | `44ac58c31a4d0990c2b8318a20c15338a709c368a1f7d0f5302f652ebb330c78` |
| `src/dragon_tiger/rules.rs` | `7e6e6c498815e3f976c91676261f252fcc731226baa73ad406bfc9c633259c41` |
| `src/dragon_tiger/app.rs` | `6549ddb81da4058826f2c5300bec62a85ca269b9089fe124603754605784e521` |
| `src/dragon_tiger/ui.rs` | `577f1bf298842dfe604862ef0a5fb833d1c9099c6d474e09a42e9a3e6e9352ef` |
| `tests/settled_results.rs` | `8e632864550330ab37ec3ea03c02cd37091bc628f80770aae01a0e90b715ae16` |
| `tests/boosted_presentation.rs` | `23d1282f59fc8463f78272c43e218e767133f1662e0dc13699adc1c63685bf4b` |

Only the financial/lifecycle source review is complete. Capture/specification scope stays partial, full native/package admission awaits root’s exact candidate, and PaperRNG/economics/onchain remain deferred. This report must not be used as a full eleven-game parity claim.
