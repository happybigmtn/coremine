# AUD-011 settlement display: keyboard and visual review

2026-10-12. Initial guidance is based on the existing standard Baccarat, shared boosted Baccarat and Dragon Tiger app/UI plus [settlement-display-plan.md](settlement-display-plan.md). Root is the source writer and Cargo owner. This reviewer owns layout, keyboard focus, amount visibility and placement-FX routing; the independent Baccarat reviewer owns settlement arithmetic and financial lifecycle. No source, Cargo, Git or existing coverage-ledger changes are authorized by this review.

## Keyboard acceptance checks

The planned `v` receipt is read-only. Its handler must run before bet/chip handlers after global quitting controls. Up/Down and Home/End select existing completed rows only, never the editable bet target or chip. Clamp empty/free-hand records safely. Arrow repeats can move receipt focus; repeated v must not repeatedly open/close it. Release events do nothing. Esc/v closes only this overlay, preserving the previous live bet/chip focus; Enter and Space are informational/no-op while it is open, never placement, deal or skip.

While open, b/i/u/x/r/d/f/Backspace, digits and table/commission commands must not mutate financial state or open another game-local transaction menu. The host retains F1/F3 and q/Ctrl-C. Inspect that the local receipt handler does not accidentally swallow quitting, and that normal host game/theme routing still works. An existing modal should consume v instead of stacking a receipt on a bet/chip/help menu.

Idle v opens the last completed record or gives an explicit no-result state; busy v has no action for this bounded design. Preserve live focus when the user closes the receipt. For standard Baccarat, its record identity must include the selected table/mode; switching tables later must not show another table's rows under the new letter. The financial reviewer checks the ownership mechanism, while this reviewer checks visible labels.

## Compact 64×22 acceptance

Standard Baccarat's current middle area is five rows with a roughly 42-column betting pane. A last-result suffix cannot reliably fit there; use the full middle width and preserve `t` as table selection. Keep its focus-following target viewport and a visible indication that v opens the full completed book, since all ten enabled targets cannot fit the compact live board at once.

Boosted has five unbordered wager rows at y12…16; Dragon has four. Each displayed target must distinguish live placed stake from completed result. A completed-only number must not look like another active chip. A missing completed target is an em dash or absent result, never an invented LOSS. Show a record label such as LAST R24 in the existing aggregate/header line, not merely WIN/Returned beside a pending new hand. Display RETURN and HALF RETURN words independently of color and signed net. They may have negative net and must remain visibly distinct from LOSS/WIN.

The current footer constraints are small: standard's final control area is two rows, boosted/Dragon have three but also render a possibly wrapping message. `v results` must appear on a row actually visible at 64×22, not as an extra line after a long status message. F1/F3/q host controls must remain visible.

An opaque 62×20 centered receipt has 60×18 inner cells. Budget every heading, column row, completed wager, totals, historical balance, focused detail and close/navigation hint. The largest roster is ten rows; avoid decorative blank lines that push reconciliation or keyboard hints out of the inner area. Principal/upfront fee may be focused detail fields when a full six-column table cannot fit, but every target's exact stake, fee, returned and signed net must be reachable with Up/Down/Home/End. No clipped or ellipsized money and no sideways scrolling. Free hand must explicitly say no wagers rather than silently showing the previous monetary row.

## Wide 132×40 acceptance

The planned approximately half-width NEXT BOOK / LAST COMPLETED panes fit ordinary five-row boosted and four-row Dragon books; standard has room for ten completed rows. Give both panes clear headings and keep the current live amount separate from the completed row principal. The historical pane's hand identity and balance-after must stay visible after a fresh wager or pending deal, while the live header shows the current balance and active money independently.

Test at ordinary fixture amounts and at deliberately wide synthetic money values within existing limits. The renderer should choose a compact/focused-detail layout when its columns do not fit. A table that looks correct at $1.00 can still truncate a $500,000 return or negative net. Color-independent result words, all digits/signs, subtotal fields and historical balance must survive the fallback. Synthetic width tests are terminal design validation, not new native branch evidence.

## Placement effects under changed geometry

AUD-012 now routes shared boosted accepted chip cues by Bet and computes live rectangles from the board's actual inner area. The proposed wide split must feed the **left NEXT BOOK pane** to this geometry, not the previous full rows[3]. Derive each prefix display width and amount digits from the same line used to render that pane. At compact size keep its existing exact mapping, x18/y12…16; at wide size recalculate the pane origin/border rather than assume the old x19/y17…21 numbers still apply.

A normal-versus-reduced color-buffer comparison after identical accepted inputs should have nonempty differences only inside the live accepted amount digits, never LAST COMPLETED, public cards, historical balance or receipt modal. The receipt overlay must be opaque and rendered after cue processing; no placement/result shader may tint modal rows. Resize cancels transient FX but preserves both record and current book. A successful result cue, if implemented, routes by completed-row identity and cannot retarget to the next book or rewrite its only legible receipt.

## Decisive review artifacts and test procedure

After root's patch/build notification, inspect source and actual built-binary previews at both sizes for these states: fresh no completed record; completed loss; mixed boosted win/loss; Dragon half returns; next fresh stake with old result retained; pending new deal with old result labeled; v modal focused first/last completed row; and empty/free-hand record. Exercise all exact money fields and the visible v/close/navigation hints. Root's independent financial reviewer checks fixture totals and historical snapshot authority.

Use explicit elapsed values for color tests. Baseline-render before rejection or placement so an empty cached area cannot mask a wrong-area shader. Compare full cells rather than text only; require a nonempty accepted cue, post-duration equality, and zero rejected-cue difference. Under modal focus, snapshot balance/book/chip/selected/round, send each forbidden transaction key and Enter/Space, and verify no change. This can prove keyboard authority, even if a screenshot of the modal alone looks correct.

## Preliminary review history

Preliminary source review of the evolving patch has identified four decision-changing layout concerns and seen their source-level resolutions: independent compact Last Rn captions, game/table context on the full receipt, per-owner seen generations so historical table revisits do not replay payout cues, and amount-only placement FX derived from the new live board pane. Narrow compact summaries now fall back to result-kind plus v details rather than clipping monetary digits.

Those observations preceded the frozen review below. Capture/specification closure is unchanged and full native animation parity remains unverified.


## Working-patch source and focused-test review

Root reported five `tests/settled_results.rs` tests passing; this child inspected their source and did not run Cargo. They assert read-only receipt input consumption, live target/chip preservation, Esc close without a casino request, repeated-v suppression, host F1/F3/quit, ordinary receipt detail labels and amounts at both sizes, ten-target visibility and close hints, synthetic wide money, and explicit free-hand replacement. Arithmetic and metadata lifecycle acceptance remain assigned to the separate financial reviewer.

Current source inspection found no keyboard authority blocker. The receipt handler runs ahead of local transaction menus, ignores Enter/Space and repeated-v, and maintains its own cursor. Its overlay renders after game FX, so both legacy card shaders and the accepted chip cue cannot tint modal contents. The minimum-size guard now preserves each game's fallback below64×22. Current compact headers independently label historical Last Rn, and clipped summary widths fall back to result words plus v rather than partial digits. Per-owner seen generations avoid replaying result effects on a historical A→B→A revisit. Shared boosted accepted cues resolve from the new left board inner rectangle; result effects resolve from separate receipt areas.

One decisive cross-change assertion was requested: settle a boosted book, expire old FX, then place a fresh target at132×40. Compare normal/reduced buffers and require nonempty changes only on live NEXT BOOK amount digits, preserving old rows/meta and excluding LAST COMPLETED/cards. Root added that assertion in the fourth boosted-presentation test; its final execution and rendered evidence are recorded below.

## Frozen audit-results-v1 review

**No blocking keyboard or layout finding in this bounded receipt increment.** Root reported 144 named Rust tests, Clippy with warnings denied and build passing; specifically all eight settled-results tests and all four boosted-presentation tests passed. This reviewer inspected their source, independently hashed the built binary, and inspected all eight retained REA rendered-frame journeys below. This reviewer did not run Cargo. The full 32-process campaign was still in progress when this report was written; repository admission and Git status belong to root's validation index.

Binary SHA-256: `3e39f3fee99b52d1bdbf1c19e24bdef78c83c42de8d1e08855f300f72fe602c9`. Every listed REA 6.2.0 artifact records that executable digest. These are controlled native process replays of ordinary-capture-linked fixtures, not additional ordinary browser observations.

All artifacts are under `research/evidence/terminal/audit-results-v1/`. Frames below were selected after the receipt's incremental PTY output had completed, before blocked inputs. The first output chunk after v can contain a partially updated screen; it is not treated as the completed modal.

| Artifact | Stable receipt sequence / time | Stable blocked-key frames checked | Artifact SHA-256 |
| --- | --- | --- | --- |
| receipt-baccarat-64x22.json | 108 / 4290 ms | 9 | `3130334124bdf6be8814fd7fe4d2d09c639e3c2ed79b10c3daddfbae03d5732b` |
| receipt-baccarat-132x40.json | 108 / 4250 ms | 13 | `a9f563bf5815c4c1ac764059b9f151fd3c5e51e602bb377b1d58d39c9789283f` |
| receipt-dragon-tiger-64x22.json | 113 / 3980 ms | 12 | `d16c559d3126e7fb840d134915fbb6fb2ca882a2321db95a2b8548329f250908` |
| receipt-dragon-tiger-132x40.json | 103 / 3970 ms | 12 | `eeda91fda9cb25e6c2d0b897cfce94652b5119209f44f91309c01f00e1ca790e` |
| receipt-lightning-baccarat-64x22.json | 221 / 8460 ms | 11 | `819893cda0d5f41afb9c1791ee5c787989fc31985565ab7f54c44aa24139a792` |
| receipt-lightning-baccarat-132x40.json | 198 / 8470 ms | 14 | `dac484c4b97f2a791cc07ac87797f66e7328de40d7b816240e645ba1ef711776` |
| receipt-golden-wealth-baccarat-64x22.json | 222 / 8450 ms | 13 | `124d146ee678ca1d85573e9ce7e9c6f7236637b1b9a6a8dea2c604a6f90d0283` |
| receipt-golden-wealth-baccarat-132x40.json | 204 / 8470 ms | 13 | `a9be2905a19ad57a4f3aff0897602d2e997a0fa6e96a3c52d5aee82fe2a0d5b6` |

Personally checked all eight rendered text frames for game/hand identity, exact target/result/principal/fee/return/signed net, focused details, totals, historical balance and complete `Esc/v close · read-only` hint. The standard Player loss shows $1.00 stake, $0.00 return and -$1.00 net; Dragon distinguishes both $0.50 HALF RETURN rows from the $12.00 Tie WIN and Suited Tie LOSS. Lightning and Golden Wealth preserve all five wager rows, upfront $0.20 fees and focused Banker matched multiplier with their respective $8.95/+$7.75 and $3.95/+$2.75 return/net. Those checks establish visibility, not a second financial oracle; arithmetic review is independent.

For each journey, every retained stable frame from 150 ms after `bixrudftco7?` plus Backspace/Enter/Space until Esc was text-identical to the pre-input receipt. Esc closed the receipt. Subsequent repeat visibly changed live balance/active stake while keeping Last R8/R12/R24/R19 distinct from fresh wager amounts. The host F1/F3/q footer remained visible in every selected receipt frame. All eight captures are untruncated and report successful exit and verified owned-process-group cleanup. Hidden-state immutability, table/shuffle/free-hand behavior and host menu routing are additionally covered by the named focused tests; text equality alone does not prove those internal properties.

Used the existing `scripts/render-preview.py` directly on retained evidence and selected timestamps to generate `/tmp/settlement-visual-review/receipt-{game}-{size}.png`; no monetary text was manually reconstructed. Personally viewed compact Baccarat, Dragon Tiger and Lightning plus wide Golden Wealth PNGs and inspected text for the remaining four. These previews explicitly omit colors and therefore establish spatial readability only. Result/chip shader localization and reduced-motion parity use the passing normal-versus-reduced buffer tests. In particular, the new split-chip test settles each independent boosted fixture, ages old FX, accepts a fresh Player Pair stake at132×40, requires a nonempty difference only on the left live amount's five cells, preserves old record/meta and checks expiry equality.

Minor accepted limitation: the standard Baccarat 64-column modal border title truncates `v close` to `v c`. Its own complete close/navigation hint and historical R8 balance are fully readable, so this does not hide identity, money or the dismissal action. The one-cell outside rim retains fragments of the covered board; they do not enter the opaque receipt interior or obscure amounts. Full browser animation parity, additional result branches and other games' receipt adoption remain outside this bounded review.

Reviewed frozen source/test SHA-256 values:

| File | SHA-256 |
| --- | --- |
| src/results.rs | `931bd9810adcf7649a4f1354684675916fad4115e56da0c98398f8cbd6614a88` |
| src/baccarat/app.rs | `9404b5351f994b0d22ee7fd7cdf79af447f41e079c1cabe257a9306995f71572` |
| src/baccarat/ui.rs | `08051b28dfd833685a502cf1ae754b9120ada83b3141ba6ada421de1d9712257` |
| src/boosted_baccarat/app.rs | `af21ed47a560cb18c00ea7d220de503aba6453a7f1ba7ddfa8825437355e8cfa` |
| src/boosted_baccarat/ui.rs | `44ac58c31a4d0990c2b8318a20c15338a709c368a1f7d0f5302f652ebb330c78` |
| src/dragon_tiger/app.rs | `6549ddb81da4058826f2c5300bec62a85ca269b9089fe124603754605784e521` |
| src/dragon_tiger/ui.rs | `577f1bf298842dfe604862ef0a5fb833d1c9099c6d474e09a42e9a3e6e9352ef` |
| tests/settled_results.rs | `8e632864550330ab37ec3ea03c02cd37091bc628f80770aae01a0e90b715ae16` |
| tests/boosted_presentation.rs | `23d1282f59fc8463f78272c43e218e767133f1662e0dc13699adc1c63685bf4b` |
