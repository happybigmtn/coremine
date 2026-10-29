Independent read-only review found **no blocking financial, privacy or Lightning-isolation defect for the fixed ordinary standard Blackjack cash-out witness**. This is independent read-only review of source, retained validation logs and four packaged REA process captures. I did not run Cargo or the process campaigns myself. General quote pricing/eligibility and other cash-out branches remain open.

Reviewed at UTC 2026-10-13T04:36:05.717177+00:00. Scope: standard Blackjack rules/capture/app/UI, Lightning Blackjack wrapper, five new cash-out tests and the exact copied ordinary fixture. No source, Cargo, Git or existing ledger changes were made. Root owns execution. The four scoped packaged journeys are independently inspected below; this does not admit the remaining full-catalog campaign or close capture parity.

| Reviewed file | SHA256 |
|---|---|
| `src/blackjack/rules.rs` | `3ac579e15dae03ecf692e34e2c821275c0fb5ff25208f86bc3abd06b835575d0` |
| `src/blackjack/capture.rs` | `a2b8a49f324e087338825a7e473347ab33aae46e1ed46ccf8a7869dd2537e44d` |
| `src/blackjack/app.rs` | `d0bb5032aba6943daf567a490ebde92e24cf11149a5019b3dcdc45c1687e0032` |
| `src/blackjack/ui.rs` | `9ad5e7853582d9a239b538b44c412a07072663a79d612b09156ae84b5bae2886` |
| `src/lightning_blackjack/app.rs` | `c1b6b6c5191c289e25ddb8dc82a60605e8ce0f6f19526708304efa3215e744ad` |
| `tests/blackjack.rs` | `10c4eefe42afe16c85fb48fd60efcdc309cc8821aa1689247b81d4810cd70ea4` |
| `games/blackjack/fixtures/ordinary-cashout-acceptance-001.json` | `7258752964116479eea53d004fceb6699b847cc55bf1872b5f758947a13304f0` |

The fixture SHA256`7258752964116479eea53d004fceb6699b847cc55bf1872b5f758947a13304f0` matches the immutable private source byte-for-byte. Its historical `schema_status`/limitations still describe the preimplementation handoff; those bytes are deliberately retained as evidence, while current native schema2 now supports the scoped journey. Do not read the old fixture annotation as a current implementation result.

The independent ordinary oracle is Mainprincipal100cents, opening wallet100000→99900, InsuranceDecline adds no stake, quoted/accepted gross163, net63 and finalwallet100063. Public opening is JS/QS20 versus AS with an anonymous hole. The transport8H is final dealer data, not a pricing input. The actual native code installs the fixed supplied quote after successful InsuranceDecline, then requires EarlyCashOut as the next captured decision; it does not derive1.63 from cards, hidden dealer information, RTP or a guessed margin.

`CashOutOffer` binds round, active seat/hand, original principal, exact public playercards and dealerupcard. Validation rejects a wrong phase/turn/round, absent/closed hand, mismatched public cards/stake/upcard, nonpositive principal, negative return and addition overflow in wallet/gross/net. It reads no dealer hole. Failed installation leaves the previous valid offer intact. `Table::decide` calls eligibility validation before consuming the offer; repeated acceptance fails after the turn advances. The quote is absent by default, reset on deal, and invalidated after a successful ordinary player decision. A rejected decision returns before that invalidation. The core's checked prevalidation protects the three additions performed by the cash-out `result` call; it is not a claim that all unrelated Blackjack accounting paths have comprehensive overflow guards.

Acceptance produces one `CASH OUT` receipt `(stake100,gross163,net63)`, keeps historical principal on the hand for display, marks it closed/stood and removes it from `active()` immediately through the closed-hand filter. The UI's active-book calculation applies the same filter, preventing a paid-out Main from appearing as active exposure. Later ordinary settlement skips the closed hand, so no Win/PUSH credit can pay it again. Original `previous` book remains Main100 and REBET debits100 rather than163; actual browser REBET was visible only, so the test's repeat/undo step is a separate local validation scenario.

The synthetic mixed-book accounting oracle is independently correct: initial principals300 (two Main100, PerfectPairs50,21+3 50) debit100000→99700; JS/QS/AS are a flush paying21+3 gross300, while PerfectPairs loses; CashOut grosses163; other KC/QC20 versus AS/8H19 wins gross200. Totalgross663, net363, final100363, four receipt rows, and subsequent repeated original book300 debits to100063. This verifies local interaction with sides and another hand; it does not become an ordinary provider mixed-book capture.

`App::decision` advances the fixture cursor only after `Table::decide` succeeds. In a validated schema2 replay the offer is installed after decline; pre-decline c, alternate decisions and held Enter confirmation do not credit it. The menu includes the exact public return, and both compact/wide UI derive dealer labels, color and total solely from `dealer_public` cards. On normal-motion acceptance, dealer_visible still exposes only AS until the existing550ms dealer reveal; receipt/wallet are already public. Reduced motion or explicit cosmetic skip can reveal sooner as the declared terminal adaptation. Pricing and offer validation remain independent of the hole: the new render-equivalence test changes8H to2C without altering the quote or screen before reveal.

Lightning isolation is explicit at the public wrapper: its decision menu contains Hit/Stand/Double/Split (or insurance), no c key route is present, and `decision(CashOut)` rejects before delegating to the shared card App or calling fee/carry sync. The synthetic isolation test even installs a quote into the inner shared Table, then proves the wrapper does not credit or create a receipt and leaves its fee/carry state unchanged. The shared Table remains a reusable local primitive; bypassing the wrapper directly is not the native Lightning input path and must not be used as a future production authority boundary.

Reviewed meaningful tests (root executed them; the retained full log is independently read and bound below):

- `ordinary_cash_out_keyboard_offer_acceptance_and_later_reveal_match_receipt`: recorded keyboard journey, exact amounts, repeated Enter rejection, one receipt, closed active exposure, timed hole gate and restored state at64×22/132×40 in both motion modes; repeat/undo is explicitly separate local behavior.
- `cash_out_fixture_and_stale_public_offers_reject_before_credit`: altered fixture/quote/round/principal/cards, preservation of prior quote, wallet-overflow rejection and repeated acceptance rejection.
- `synthetic_cash_out_mixed_hands_sides_and_ordinary_decisions_remain_independent`: literal mixed-book oracle above and no duplicate CashOut receipt.
- `public_cash_out_offer_does_not_depend_on_hidden_hole_and_lightning_opts_out`: render-equivalence, fixed public quote, Lightning wrapper isolation and absent default ordinary quotes.

- `synthetic_successful_decisions_invalidate_supplied_cash_out_quotes`: exercises each successful Hit/Stand/Double/Split, rejects stale quote reinstallation and asserts no cash-out return/receipt was credited.

Root retained the first ordinary64×22 test failure at `research/evidence/terminal/blackjack-cashout-v1/failed-layout/cargo-test.log`: the compact layout compressed dealer inner rows and hid the quote/faces. The reviewed correction reduces compact player minimum8→7, preserving three dealer inner rows at22high. The full retained failed-layout log was independently read; SHA256`d1b87a5438ae2fd32093015e44172991809598d8538d29e61b15109cfb479f8d`. The independently read retained full log now includes all15 standard Blackjack and8 Lightning Blackjack tests passing after this correction, including the five new cash-out tests.

Residual risks/testing gaps are bounded, not blockers for this single witness: successful Hit/Stand/Double/Split quote invalidation is now directly asserted by the fifth test, while preservation after a rejected ordinary player decision remains source-reviewed rather than directly asserted; added overflow guards have a direct wallet-boundary test but not separate lastgross/lastnet boundary tests. No real quote after Hit/Double/Split, multiple-seat ordinary cash-out, lower-than-principal quote, provider offer replacement/expiry, disconnected offer freshness, general pricing/rounding or fee model is admitted. Dealer drawing after a hypothetical cash-out with upcard below17 is local policy, not closed by the AS/8H capture. The cash-out fixture guard remains a single witness with no RNG fallback. The four scoped cash-out packaged journeys below are verified for the frozen candidate; remaining whole-catalog campaigns and broader admission belong to root's separate validation index. The ordinary Double visiblewallet1000 versus transport1002 contradiction and Split acceptance gap remain open in the separate decisions report.


Independent retained-log and packaged inspection completed at UTC2026-10-13T04:46:03.326634+00:00. All three complete successful logs were read, their digests were recomputed against`commands.json`, and exactly150 named `... ok` test lines were counted (not just Cargo's zero-test library/binary targets). Clippy with `-D warnings` and the binary build completedexit0. The preceding failed compact-layout log remains preserved above. No failed evidence was removed.

| Log in `research/evidence/terminal/blackjack-cashout-v1/` |SHA256|Exit|
|---|---|---|
| `cargo-test.log` | `7593cde1fd9dbd108ad13dc7c9e15e22718e752329f712dfb755cd392b51935b` |0|
| `cargo-clippy.log` | `da0c110441e8402a321b7a02457f6c36cfece4a65acea0a8200d3d22d427c7f4` |0|
| `cargo-build.log` | `8c233a54790c4800d3dd585436af679aa838da259bfdb129412e2d51cdb75cdc` |0|

The frozen candidate is uncommitted/no Git candidate SHA, binarySHA256`04ce7176ea9eb09e83d2ff0d707d0d8511da1d02fce22a0a84759d00d2fa500e`, source-and-tests digest`1a47edb6955dace9f7364b2fe8eb02171f4599f09f6aac0092cf431208c71240`. Every reviewed source/test hash matches its candidate-before index. All four REA6.2 captured process manifests identify this exact binary, all ten planned inputs are recorded as dispatched, process exitcode0, and `truncated=false`. These assertions are independently inspected, not inferred from the scenario filenames.

The table uses `(rendered-frame sequence, normalized at_ms)`. The provider buckets timing to10ms, so these are capture positions rather than exact unrounded event latency.

|Capture file in the campaign directory|Frames|First public quote|First credited wallet|First public8H|First stable restored receipt|
|---|---|---|---|---|---|
| `native-blackjack-cashout-132-normal.json` |242|(109, 3210)|(135, 4000)|(151, 4560)|(203, 6350)|
| `native-blackjack-cashout-132-reduced.json` |133|(60, 1210)|(87, 2000)|(87, 2000)|(89, 2000)|
| `native-blackjack-cashout-64-normal.json` |246|(111, 3200)|(137, 4000)|(155, 4580)|(208, 6380)|
| `native-blackjack-cashout-64-reduced.json` |119|(50, 1200)|(76, 2000)|(76, 2000)|(76, 2000)|

- `native-blackjack-cashout-132-normal.json` SHA256`cd1e7adfa2d4a86477ef926f7b3befa68bb41c2528200515b1d875d6e489686a`.
- `native-blackjack-cashout-132-reduced.json` SHA256`74aaa9b6c386e4a7cdc5ef312f2db1948980496b6a0a6afd9313f6368f387f33`.
- `native-blackjack-cashout-64-normal.json` SHA256`db8608ebb57c5d08c7318497a0c3e7be268504a8051e8147fb0315acbcd40e35`.
- `native-blackjack-cashout-64-reduced.json` SHA256`683529c1715d16c3f4c02a9497119ec5bd5b285c5a9fa7e68c0730413c2abf48`.

Every preacceptance rendered frame lacks8♥ and dealer publictotal19; the public offer shows JS/QS andAS with total11soft and an anonymous hole. Typing c to highlight the menu does not debit or credit before Enter. Every first credited frame shows Balance$1000.63, Active$0.00, Returned$1.63 and Net$0.63. In both normal-motion runs the hole appears later, approximately560–580ms after the first credited frame; in both reduced-motion runs it appears in that first postacceptance frame, after the acceptance input. Reduced mode is a separately labeled adaptation, not a provider-baseline timing match.

Stable restored frames show exactly one visible CASHOUT receipt label with stake$1/net$0.63, dealerAS/8H19 and BETTINGRESTORED. The compressed frame stream can expose intermediate ANSI overprints:132-reduced frame87 contains the newly settled header alongside leftover popup lines; frame89 at the same normalized2000ms is the complete receipt. The review therefore checks the first stable complete receipt, rather than treating an intermediate parser snapshot as a retained modal or financial defect. No future-hole leak occurs in those intermediate frames.

Across all frames the wallet trajectory is exactly`1000.00 →999.00 →1000.63 →999.63 →1000.63`: the last two changes are deliberate native REBET then Undo. No duplicate1.63 credit or ordinary Win replacement appears. This process observation supports one-credit behavior along the recorded journey; exact receipt-count/idempotence under repeated input is additionally asserted in the unit tests. Restored controls are also exercised locally by those native REBET/Undo inputs, beyond the source browser's merely visible REBET. They do not retroactively close the browser next-hand execution gap. General pricing and all unrelated ordinary branches remain open.
