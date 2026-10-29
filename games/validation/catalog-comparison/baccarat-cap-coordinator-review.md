# Baccarat effective-cap and coordinator review

Independent offline review, 2026-10-13. Read retained actual-iframe/CDN evidence, configuration and native source/tests. No browser, Cargo, source/ledger edits or Git actions. Only this report was written. Scope: AUD-008/AUD-009 implementation guidance; this does not close capture or terminal parity.

## Decisive conclusions

1. The aged-shoe reference client clips a requested side increment to remaining coefficient room, including a visible reservation below that target’s nominal minimum. This does **not** establish that the below-minimum wager is submitted or settled: the same captured source filters invalid targets again before `PlayGame`.
2. The loaded reference source sends wagered `PlayGame` for **one current shoe**. The explicit batch operations found are free hands and shuffles. A one-DEAL twelve-shoe wager coordinator is not established by this evidence. AUD-009’s existing wording overstates the observed wagered behavior; do not implement that premise from the report alone.

## AUD-008: ordinary preview versus submitted book

`ordinary-roster-mixed-v1/recording.json` records normal motion, 513 timestamped frames, scene-specific canvas bounds and intended Player, Banker, Tie then PlayerPair clicks. Aged Commission A already has67 historical hands. Named snapshots show wallet 1000 →999 →998 →997 as the three 1-unit main previews are placed. The next requested 1-unit PlayerPair click produces wallet 996.40 and total 3.60. The intended total 4 predicate times out; failure JSON and final snapshot are retained. The failure-final snapshot shows the 20%-of-main condition and the Pair nominal minimum 1. Target intention is known from the companion recording; no submitted wager identity or settlement was captured for this click. The network contains no `PlayGame` for this campaign.

The actual `GameSetup` at network event 12 independently supplies shoe A `cardsLeft=72`, state Burned; pair max 625, PerfectPair max 25, EitherPair max 1250, Bonus max 250; coefficient 0.2 for all side targets. It differs from the separate sanitized fresh configuration fixture: fresh A has 374 cards left, normal pair/PerfectPair/Bonus maxima and coefficient 0.5 only for PerfectPair/Bonus/SuperSix. Commission A–F and No Commission G–L remain independently configured; the presence of a SuperSix coefficient key in Commission setup does not enable that target. Availability is additionally gated by No Commission and configured spots.

Actual loaded source `61bd…js`, module 18559, coefficient validator `I`, character offset 52101:

- Combined-main helper `qD` sums exactly Player, Banker and Tie (module 28805 at 51075; main roster module 9549 at 48572).
- If configured coefficient exists and combined main is zero, return Fatal/PlaceMainBetFirst.
- If current target + requested exceeds coefficient × combined main, return `resultBet = min(requested, cap - existingTarget)`. It is a Warning when positive room remains; Fatal when the existing stake already equals cap. Validator-loop warnings can replace the candidate increment; they are not automatically rejections.
- The max-spot validator likewise supports truncation (offset53800 onward), but general max clipping has static evidence only in this slice. Insufficient-wallet validation is Fatal; do not silently clip to wallet from this observation.
- MinBetSpotValue is a Warning, not Fatal (around 54200). Thus a60c preview can be visible even though the displayed Pair minimum is1.

Submission is a separate transition. `currentValidBets` at 413441 revalidates every existing target with increment 0. Its error callback deletes the target if a warning has no `resultBet`; otherwise it reduces the rejected portion. For a hypothetical actual PlayerPair 60c at a 60c coefficient cap, coefficient validation passes but the unchanged 1-unit minimum emits a warning without a replacement, so this source path removes it. `processBetsToSend` at 411327 replaces the preview book with valid bets, reserves their total and serializes only them. **Do not let a preview-only 60c Pair settle in native rules and label that faithful.** The ordinary target-specific submission/refund still requires a fresh witness; static analysis is not an ordinary settlement receipt.

The native implementation currently rejects the original requested amount atomically in `Table::eligibility`, before `Table::place`; it therefore cannot show this preview. `App::place` records undo and prints the requested chip amount. Its menu disables using that same eligibility. `start_deal` does not perform reference-style minimum filtering, so adding only coefficient truncation would introduce a settlement discrepancy. Native minimum-removal protections and atomic book double/repeat are separate policies; they are not covered by this ordinary preview exception.

### Smallest safe implementation recommendation

Prefer a typed preview quote / submitted-book distinction before adding this behavior. One quote should expose requested increment, effective reserved increment, warning and eventual submission validity. Revalidate on confirmation; debit, undo and confirmation text must use effective reserved cents once. At deal, validate the whole book independently, refund removed preview stakes, then commit only that submitted book. Preserve the previous completed receipt through failed validation; no fresh hand or RNG consumption should occur on a rejected deal. If this extra transition is not being implemented now, keep below-minimum clipped Pair acceptance open rather than settle it incorrectly.

A narrower source-supported local preview could clip a target whose configured minimum permits the 60c total (for example PerfectPair nominal 50c), but no ordinary 60c PerfectPair settlement is captured here. Label any such fixture synthetic/source-derived until the companion browser confirms target identity, `PlayGame` principal, result and restored controls. Do not propagate standard Baccarat’s policy to Lightning/Golden Wealth Baccarat or other games.

Use per-shoe supplied limits/coefficient maps as the authority for replay/configuration. The current native `cards_dealt>=312` adjustment is a local heuristic; this aged observation proves the supplied map, not the exact live server threshold/transition timing. Fractional coefficient cent rounding, min-warning presentation, oversize max clipping, dependent-side reduction/movement and repeat/double clipping remain separate evidence questions.

Meaningful literal oracles: 300c combined mains, 100c intended increment, 60c accepted preview gives balance 99640/active360; a second capped attempt must not debit again or create undo history; undo restores 99700/active300. Under the source-derived PlayerPair submission-filter path the 60c is removed/refunded before deal, leaving balance 99700/active300. These are preview/source oracles, not captured mixed settlement values. Any eventual actual settlement fixture must bind submitted target/stake and prove gross/net/balance independently.

## AUD-009: actual observable operations and ordering

The primary source’s deal reaction `CH` at 210168 reads `currentTable`, current global bet book, stores last bets keyed by shoeName, filters the book, closes betting, pauses balance updates, and calls `sendBets` once. Sender at 471494 builds `PlayGame { bets, table, shoeName, tags }`; it has one shoeName. The reliable `ordinary-player-v4/network.json` corroborates request event 29 with shoe A / Player 1 and result event 31 with the same shoe, payout Player 0 and balance 999. That is one ordinary round, not a batch witness.

Reference table selection has one `currentTableName` and one current shoe. `activeTables` at 221465 is the complete six-table map of the selected Commission/NoCommission group, not twelve joined wager books. Leave/reset paths (around 239391 and 535972) undo the current uncommitted bets before returning to the hall or changing table; native preservation of multiple pending books across table switches is presently a local adaptation, demonstrated by `bankroll_edit_controls_and_table_sessions_restore`.

Explicit source operations:

| Operation | Input/result and source behavior | Ordinary corroboration here |
| --- | --- | --- |
| Wagered deal | One `PlayGame`, one shoe; `GameResult` handler at 190460, duplicate-next-game-id guard, one selected reveal/receipt | Reliable ordinary Player1 loss, one shoe |
| Single free hand | `PlayFreeGame`, current shoe; clears/refunds current preview before request | Existence/source only for this audit |
| Free-hand batch | `PlayFreeGameMulti` with `shoeNames` from `Object.keys(activeTables)`, current group’s six shoes; source `$u` at 248115 clears current preview if included | No actual batch request/result captured in retained witnesses reviewed |
| Free batch result | `FreeGameResultMulti` at 189844 maps payload results to per-shoe state, updates widget/table states, animates only selected result when applicable; otherwise updates each next-game identity | Source-derived ordering only |
| Shuffle batch | `ShuffleShoeMulti` / `ShoeShuffledMulti`; per-result shoe resets plus `nextBetLimits`/`nextCoefficientReductions` | Source only; manual cut/burn paths remain independent |

`Pi` at 184436 maps each result into card hands, played-card ordering, shoeName, nextGame identity and optional balance/payoffs; `Yi` maps submitted target amount to its returned payoff. `Ki` distinguishes standard paid result, free result and FreeHidden result; hidden-count results construct UnknownCard placeholders and must not reveal ranks/suits. `Vi` at 180637 stages public deal/reveal/resolved/return, then updates shoe state, nextGameId and reopening. `GameResult` applies next limits/coefficient maps after awaiting that flow. Free batch iteration order in captured code is response-array order for state updates; it does not establish sequential visible twelve-table results or simultaneous paid settlement ordering.

Native has 12 independent local `Table`s but one App `Reveal`, one selected table and one wallet value copied into every table through `sync_balance`. `start_deal/finish` advances and settles only the selected table. Current `joined[]` can mark multiple selected tables but is not a reference-paid-batch proof. Do not sum 12 copied balances as 12 wallets. Per-table round/history/completed receipt remain independent; global wallet must debit preview stakes and credit each submitted settlement exactly once.

### Minimum missing behavior and safe next decision

A reference-style **six-shoe free-hand batch**, with independent cards/history/next-round state and only selected-shoe public animation, is a better supported coordinator candidate than an invented wagered 12-shoe DEAL. A local implementation must distinguish Commission and No Commission group, clear/refund included preview stake once, record explicit zero-wager completions without paid receipts, avoid hidden-card leakage, and update every included shoe once. It should be labeled source-derived until an ordinary batch witness corroborates input, result-array order, selection, cards/history, unchanged wallet and restored controls.

Before changing cross-table pending-book behavior or implementing paid batching, obtain a bounded ordinary selected-shoe switch/leave witness with a pending stake and a six-shoe free request/result. The live-capture agent owns the sole browser; no new browser was launched by this reviewer. If live evidence later demonstrates a different paid-multi interaction, bind its actual request(s), independent configurations, per-shoe round identity, public order and one-wallet reconciliation; do not infer it from catalog wording.

Capture, specification, native and economics states remain separate. This review supplies implementation decisions and corrects unsupported premises; it does not close AUD-008/AUD-009 or edit their ledgers.

## Exact evidence/source bindings

All static offsets above are character offsets into the exact retained loaded script, not byte offsets or ordinary execution proof. Private network records are referenced locally; no session/request identifiers or authenticated URLs are reproduced here.

| Reviewed artifact/source | SHA256 |
| --- | --- |
| `games/baccarat/exceptions.json` | `c06e7834919a7d93616fed63a79c564287500018b0198977f9403384d400456f` |
| `games/baccarat/fixtures/configuration.json` | `7d86bf472b138e3043cdc67429bc636559243fc7ba4a6f06fbcaa787dedd095d` |
| `src/baccarat/rules.rs` | `711f6a24e9895d52fc102a5d6b3db51be23437d589ff83399bbe8c2ef751e45e` |
| `src/baccarat/app.rs` | `9404b5351f994b0d22ee7fd7cdf79af447f41e079c1cabe257a9306995f71572` |
| `src/baccarat/ui.rs` | `08051b28dfd833685a502cf1ae754b9120ada83b3141ba6ada421de1d9712257` |
| `tests/baccarat.rs` | `cc15afbc52326f9c8d1e7fb9bb5c5548e989d20a9bca1524d4227357b6235215` |
| `research/evidence/baccarat/ordinary-roster-mixed-v1/network.json` | `2edb3e540e37db336b7baea2d0a81d77ce1099751e316e39444e6f5b74b96b14` |
| `research/evidence/baccarat/ordinary-roster-mixed-v1/recording.json` | `8c61b40306179f175dd2d335f9fc885747fe776f4a3bfeada161d83e79823471` |
| `research/evidence/baccarat/ordinary-roster-mixed-v1/failure.json` | `4e7876101d77cf267bb5a2a7cf07744788fd8f1afad3391a3371fa06f91f75da` |
| `research/evidence/baccarat/ordinary-roster-mixed-v1/failure-final.json` | `6914832f05e42ef4fc7f4de7bd7ce013872bdb4204d2a25b6a897811d39df41c` |
| `research/evidence/baccarat/ordinary-roster-mixed-v1/tie-placed.json` | `3e01db0ed73853fa851f197ca8eb540b1ad2ca3c99e1736c811be2673f20d14f` |
| `research/evidence/baccarat/ordinary-player-v4/network.json` | `cd19ce30027e2aeac936d2c89a80a91f459eeaf6bb16055bd3982f6919a98016` |
| `research/evidence/baccarat/ordinary-roster-mixed-v1/cdn/61bd704692d9676293532420b9bef9dfd7f826cbade8317ff7614475f8fc9f59.js` | `61bd704692d9676293532420b9bef9dfd7f826cbade8317ff7614475f8fc9f59` |
