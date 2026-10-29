# Compact controls review — Dream / Blackjack / Lightning Blackjack

Reviewed 2026-10-13. Read-only source, test and retained-frame inspection; no Cargo, browser, source edits or Git operations. The only file written by this review is this report. Root is implementing the repair concurrently; the exact reviewed source hashes are below. This report separates proven historical process defects from the newer, unexecuted helper snapshot.

## Findings

The retained 64×22 Dream and Blackjack processes lose useful keyboard hints. Two independent causes combine: game controls are drawn with a nonwrapping `Paragraph` beyond their row width, and `CasinoApp::render` subsequently paints the 29-cell global controls on the bottom-right of the same row. At width64, game-local hints have only columns0–34 on the last row. All three game UIs previously assumed that entire row was available.

| Game | Exact retained footer evidence | User-facing loss |
| --- | --- | --- |
| Dream Catcher | `native-dream-number1-64.json`, frame5,20ms: `b bets →number→Enter · i chips · a all · Space spin/quick/contin`; last row `u undo · x clear · d double · r rebF1 games · F3 themes · q quit` | The continuation label is cut; rebet is cut into the global footer; `? help` disappears entirely. |
| Standard Blackjack | `native-blackjack-cashout-64-normal.json`, frame4,20ms: `b bet/decision menu · i chips · Enter place · Space deal/skip · `; second row `h hit · s stand · d double · p split · y/n insurance · u undo · `; last row `? help · F1 games · F3 themes · q qF1 games · F3 themes · q quit` | Seat navigation, clear and repeat disappear. Global controls duplicate and join midword. Help itself remains visible. |
| Lightning Blackjack | Reviewed source originally supplied a78-cell second line and38-cell final line to a64-column nonwrapping footer. The inspected process witness is132×40: its final row prints the global group twice. | At64 the edit group would end `u/x/r und`, losing clear/repeat meanings, followed by the same last-row collision. This64 claim is source-derived, not a captured64 native witness. |

Historical first/second-line widths: Dream66/78, Blackjack71/82, Lightning Blackjack56/78; global-bearing Blackjack/LBJ last lines38. These strings use only single-width glyphs. The host global string itself is29 cells. The independent kernel-PTY script starts132×40 and resizes80×24; its successful cleanup records do not supply a64×22 Lightning Blackjack footer witness.

## Current repair snapshot and smallest remaining correction

During this review root replaced the three footer calls with `presentation::render_local_controls` and shared `GLOBAL_CONTROLS`/`GLOBAL_CONTROLS_WIDTH`. The helper draws one explicit row per string and restricts the physical final row to `area.width -29`; the host owns the final29 cells. This is the smallest useful structural fix: it retains the existing footer allocations, card geometry and chip/message rows, and does not change betting input or settlement.

The reviewed helper snapshot still has a one-cell clipping error: both Blackjack/LBJ use `u undo · x clear · r repeat · ? help` (36cells), while Dream uses `u/x/d/r undo/clear/2×/rebet · ? help` (36cells). Their final-row region is35cells at64×22, so each ends `? hel`. Shorten each to at most35 cells, for example:

| Footer | Width-safe proposed local last row | Cells |
| --- | --- | --- |
| Blackjack / Lightning Blackjack | `u undo x clear r repeat · ? help` | 32 |
| Dream | `u/x/d/r undo/clear/2×/rebet · ?help` | 35 |

These are suggestions, not implemented or process-verified outcomes of this review. Preserve the keyboard menu’s own mnemonic/Enter instructions; shortening the permanent overview must not remove the actual confirmation prompt from `b`/`i` popups.

Standard Blackjack also labels arrows `←→ hand`, but `App::handle_key` changes `selected_seat` only while betting. Rename that hint `←→ seat`; split-hand progression is controlled by rules, not these arrows. Lightning Blackjack is one-seat and should not acquire this hint. Keep any cash-out hint conditional on a public offer in standard Blackjack; do not add it to Lightning Blackjack, whose wrapper rejects CashOut. The current public cash-out journey label already displays `c Cash Out $1.63`; no missing generic cash-out shortcut is established here.

No extra row is necessary. At64×22 Dream currently budgets2 header +7 wheel +6 betting board +5 information +2 footer. Blackjack budgets4 header +5 dealer +7 player +3 chips/message +3 footer. Lightning Blackjack budgets4 header +4 qualification +8 cards/consequences +3 chips/message +3 footer. In particular, do not recover footer space by undoing Blackjack’s recent seven-row player allocation / three-inner-row dealer fix: the64 cash-out offer and concealed-hole rendering depend on that geometry. Keep each variant’s actual chip roster unchanged.

Contextualizing action hints by phase is optional additional polish: while animations are busy the games accept skip/continue but reject most betting shortcuts; insurance and player decisions have different eligibility. This is not required to eliminate the measured overlap and must not expand this repair into new input semantics.

## Existing tests and missing acceptance evidence

- Dream `menu_confirmation_and_both_terminal_sizes_preserve_visible_stakes` directly renders the game at64×22 and132×40, asserting stakes/title and hit-region count. `ordinary_three_numbered_receipts_follow_keyboard_public_gates_and_spatial_payouts` covers receipt/payout geometry. Neither verifies the host-composited footer.
- Blackjack `persistent_finances_are_visible_before_during_and_after_captured_hand` and the cash-out public-privacy/receipt test directly render App and verify finances/offer/cards. The hidden-hole comparison can pass with both buffers identically clipped.
- Lightning Blackjack’s keyboard test validates accepted costs/menu confirmation; hidden-dealer buffer equality includes64×22 but does not establish usable controls. Carry/fee tests do not close this layout obligation.
- Casino tests render the selector, shared chip popup and theme at multiple sizes, but their assertions do not establish complete game keyboard hints after the host overlay.

Meaningful regression criteria for the root writer:

1. Render full `CasinoApp` at64×22 with each game active and modal closed, not only game App. Check local action labels and help are complete inside their owned regions; check the global `F1 games · F3 themes · q quit` appears exactly once, at the reserved last-row region, without a joined fragment such as `r rebF1` or `q qF1`.
2. Dream betting shows discoverable bet/chip/all/edit/rebet/help routes; its ordinary multiplier continuation shows a readable Space continuation cue. Blackjack betting retains seat navigation, undo, clear and repeat. Both Blackjack variants retain hit/stand/double/split and insurance guidance in their appropriate contexts. A hint must not promise a shortcut absent from that variant.
3. Check these facts after `b`/`i` popup dismissal, after settlement and after returning from F1/F3. A resize64×22→132×40→64×22 should not leave duplicated or stale footer text. Select controls and verify the indicated actions still execute through the existing grammar; do not merely assert a helper echoes its own input strings.
4. Preserve card/chip acceptance independently: standard Blackjack’s public dealer upcard, concealed hole and offered cash-out amount remain visible at64×22; Lightning Blackjack’s public card/qualification state and six variant chip labels remain visible; Dream’s six bet targets remain reachable. Keep existing hidden-card equality checks. This footer-only change should not move or resize card/chip areas.
5. Retain a fresh installed-REA native64×22 process witness for Lightning Blackjack and refreshed Dream/Blackjack snapshots against the exact repaired binary. Historical green receipts and kernel cleanup are not current compact-controls admission.

Capture completeness, native parity and engine integration are unchanged by this review. No new ordinary browser branch was captured; proposed/source-inspected footer fixes are not claimed as packaged verification.

## Evidence binding

Historical process artifacts are under `research/evidence/terminal/dream-mega-receipts-v1`. Their manifest identifies installed REA6.2.0, PTY provider3, binary `f807378bed09026c63fafca8318b63bb83d070aedba7e840f1a148b3f3b690bd`. Historical candidate source/test digest is `e88c86dbbddc1d9acd7d89f9ed07d6c630c84c081fc0ee12b2cfe1cf3ca5de9e`; newer helper source must receive its own candidate binding.

| Retained artifact | SHA256 |
| --- | --- |
| `native-dream-number1-64.json` | `e093b8f3886aae75d4d5404b93819ece2af6985276756451df7acf276b6c9091` |
| `native-blackjack-cashout-64-normal.json` | `a039f7e44012c5c52c327a8e88b3571884051e7780c92de1a56cceb664e62791` |
| `native-lightning-blackjack-capture.json` | `989114244b79f93c1ded485b0eee0e070882432002e88cc6b343fb417b8dec97` |

| Reviewed current source/test file | SHA256 |
| --- | --- |
| `src/casino.rs` | `79594e7e8db33580523c1fe5c304b999e156ba766b05406286fd67017a8611ed` |
| `src/presentation.rs` | `cd985086bb122b5f86442e9a6bf4549a2ad410cffe30029292528c12770dedc9` |
| `src/dream_catcher/ui.rs` | `6a4f4a729338b77a65ce100d8aecd0157fcbd833a58c583b4de2d71d53d1b144` |
| `src/dream_catcher/app.rs` | `39c3d5e25896a31664071e715b5930fa2409a086bad2de04d4b43c71beb3d6d7` |
| `src/blackjack/ui.rs` | `f5b827335964169737c5858dbc2b2ba1d5f37e734db08972ba836e823ba54bfd` |
| `src/blackjack/app.rs` | `d0bb5032aba6943daf567a490ebde92e24cf11149a5019b3dcdc45c1687e0032` |
| `src/lightning_blackjack/ui.rs` | `08a5339aaa1fa41797443f6d7248cd28c5f268dd88461483eba518f53fc7fb0c` |
| `src/lightning_blackjack/app.rs` | `1be00982edc2f98a6d31cfe09966c0a2af7d4fd10f16dc9a132bdc0e63ab227a` |
| `tests/casino.rs` | `39d24c3cbf69fd89612cea8565703ad4d884024059d7e9470fd5d4779b032156` |
| `tests/dream_catcher.rs` | `8430ae65bcdfa6004aa3e6eff9d0829f81740fa92b55d8ea538091ac3b91c2df` |
| `tests/blackjack.rs` | `10c4eefe42afe16c85fb48fd60efcdc309cc8821aa1689247b81d4810cd70ea4` |
| `tests/lightning_blackjack.rs` | `a23cdf9566f16561784dbb4f6ea7669a919f9c162ba0bc052fe1807528e1bb7b` |
