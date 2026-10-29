# Standard Blackjack Cash Out presentation review

Initial independent source inspection did not identify a single-hand authority/keyboard defect, but root’s actual targeted run then found a **64×22 layout blocker**. The failed Buffer output was independently read and retained. Root corrected the compact spatial budget; root reports the corrected fresh invocation passed 15 Blackjack and 8 Lightning Blackjack tests. All four packaged process records are now independently inspected against the frozen binary; the captured single-hand Cash Out slice passes the reviewed money, input, public-card and compact-layout checks. This review has not run Cargo. Root owns test execution, source and binary admission.

## Runtime failure retained and corrected source

The first targeted execution failed at the real offer-screen Buffer assertion: the $1.63 Cash Out row was absent at64×22. Its Buffer also showed dealer tiles as border-only fragments with neither public AS nor a usable anonymous back. The previous vertical budget4+5+Min8+3+3 required23rows in a22-row frame; the layout solver reduced the dealer/Journey stage to4rows, leaving only2interiorrows. The third Journey line and middle card face row disappeared. Initial source inspection and merely reading test assertions did not establish runtime visibility.

Root changed only the compact player/body minimum to7, retaining8for the large layout. The compact budget now totals22rows, preserving the intended5-row dealer/Journey stage and3interiorrows. The correction is source reviewed. Root reports 15 Blackjack and 8 Lightning Blackjack tests passed in a fresh invocation; this reviewer did not execute Cargo. The four actual packaged process records now independently confirm the correction. Retained failed log: `research/evidence/terminal/blackjack-cashout-v1/failed-layout/cargo-test.log`. `synthetic_successful_decisions_invalidate_supplied_cash_out_quotes`, the fifth new test, checks that successful Hit/Stand/Double/Split invalidate supplied quotes rather than permit reuse against a changed hand.

## Captured journey and keyboard mapping

The fixture supplies the exact observed Main $1, Player JS/QS20 and dealer public AS opening. Insurance is offered first; Cash Out is absent then. Declining insurance supplies the captured $1.63 quote. Source routes `b` to contextual decisions; `c` highlights Cash Out $1.63 and Enter accepts. The direct `c` shortcut uses the same acceptance method. Release/Repeat of nonnavigation actions are rejected, so Enter Repeat cannot produce a second payment. Accepted quote returns $1.63, yields $0.63 net and balance$1,000.63, and clears live Main exposure while preserving receipt principal.

Quoted amount is visible in the Journey panel and shared decision popup. At minimum64×22 it must remain readable beside Balance, Active, Returned and Net; tests explicitly inspect these Buffer contents at both64×22 and132×40, with normal/reduced motion. The receipt is labeled CASH OUT rather than ordinary WIN. Normal mode credits the already-public accepted quote while retaining an anonymous dealer hole until the later dealer reveal. Reduced mode intentionally skips cosmetic staging while reaching the same final accounting/result. Final controls return to betting; local repeat/undo is separately tested and is not promoted to browser REBET-click evidence.

## Visibility, quote binding and stake lifecycle

`Table::validate_cash_out_offer` binds supplied quote to active round, seat, split-hand index, principal, exact public player cards and dealer upcard; stale/negative/overflow offers fail before credit. It does not use the hidden hole to compute a price. App forbids decisions while cosmetic card motion is active. Quote-bearing menu entries therefore occur only after opening cards are public. On acceptance `cash_out_gross` closes that hand; active accounting excludes it, the decision turn advances, and final main settlement skips it. Side wagers/other hands retain their own settlement records.

A preliminary suspicion that the settled sidebar could resurrect the closed principal was withdrawn after tracing `Table::settle`: it zeros seat stakes/hand stakes. During the acceptance-to-dealer interval both active accounting and sidebar exclude the cashout hand; the CASH OUT receipt retains its original stake/net. No source change was requested for that withdrawn suspicion.

## Meaningful assertions inspected, execution owned by root

- `ordinary_cash_out_keyboard_offer_acceptance_and_later_reveal_match_receipt`: normal/reduced, both sizes, highlight/Enter journey, insurance separation, offer amount, Repeat rejection, one receipt 100/163/63 cents, balance/active display, hole hidden before and through549ms then visible550ms, final totals/restored controls, local repeat/undo.
- `cash_out_fixture_and_stale_public_offers_reject_before_credit`: malformed captured metadata, wrong round/seat/hand/principal/public cards/upcard, negative quote, overflow, no second credit.
- `synthetic_cash_out_mixed_hands_sides_and_ordinary_decisions_remain_independent`: cashout+ordinary Stand+side returns compose and pay exactly once. This is a synthetic accounting check, not mixed ordinary capture proof.
- `public_cash_out_offer_does_not_depend_on_hidden_hole_and_lightning_opts_out`: actual pre-reveal Buffer invariant under changed hidden card; standard demo invents no quote; Lightning variant refuses inherited acceptance/fee/carry changes without its own witness.

The focused tests assert receipt model amounts and on-screen CASH OUT/header totals. They do not independently assert every wrapped sidebar monetary substring; the actual process-frame review below now checks those amounts. A modal-cancel/live-resize path is not exercised by these four scenarios. I have not run Cargo.

## Declared limitations and remaining gates

The exact captured quote is supplied evidence; general pricing, eligibility, margin, rounding across stakes/cards, quote expiry/withdrawal, after-Hit/Split/Double and ordinary mixed-side acceptance remain open. Generated local hands get no invented offer. Lightning Cash Out remains independent and unavailable pending its own quote/fee/carry evidence. Shared card effects/keyboard/menu geometry remain presentation; quoted settlement is game-owned exact-cents authority, with no new EDGE/PaperRNG/onchain semantics.

At source-review time fixture `schema_status` still called schema2 proposed/unsupported and product BJ-R4 still called Cash Out unimplemented. Root was notified to update these documentary completion claims only when new validation is admitted. This report does not close broad pricing or full Blackjack parity.

## Reviewed source identities after root-reported focused pass

| File | SHA256 at read-only review |
|---|---|
| `src/blackjack/rules.rs` | `3ac579e15dae03ecf692e34e2c821275c0fb5ff25208f86bc3abd06b835575d0` |
| `src/blackjack/app.rs` | `d0bb5032aba6943daf567a490ebde92e24cf11149a5019b3dcdc45c1687e0032` |
| `src/blackjack/ui.rs` | `9ad5e7853582d9a239b538b44c412a07072663a79d612b09156ae84b5bae2886` |
| `src/blackjack/capture.rs` | `a2b8a49f324e087338825a7e473347ab33aae46e1ed46ccf8a7869dd2537e44d` |
| `src/lightning_blackjack/app.rs` | `c1b6b6c5191c289e25ddb8dc82a60605e8ce0f6f19526708304efa3215e744ad` |
| `tests/blackjack.rs` | `10c4eefe42afe16c85fb48fd60efcdc309cc8821aa1689247b81d4810cd70ea4` |
| `games/blackjack/fixtures/ordinary-cashout-acceptance-001.json` | `7258752964116479eea53d004fceb6699b847cc55bf1872b5f758947a13304f0` |

## Independent packaged process-frame review

The four installed REA6.2 native process artifacts are now present and independently inspected. All share executable SHA256 `04ce7176ea9eb09e83d2ff0d707d0d8511da1d02fce22a0a84759d00d2fa500e`, independently rehashed from the built executable. Each exits0, is nontruncated and reports its owned process group verified. The latest full Cargo log was independently read: **150 named tests passed**, including all five new Cash Out tests. Clippy/build logs complete successfully. This reviewer ran no Cargo or executable/browser campaign.


Independently inspected log identities: `cargo-test.log` SHA256 `7593cde1fd9dbd108ad13dc7c9e15e22718e752329f712dfb755cd392b51935b`; `cargo-clippy.log` SHA256 `da0c110441e8402a321b7a02457f6c36cfece4a65acea0a8200d3d22d427c7f4`; `cargo-build.log` SHA256 `8c233a54790c4800d3dd585436af679aa838da259bfdb129412e2d51cdb75cdc`; `failed-layout/cargo-test.log` SHA256 `d1b87a5438ae2fd32093015e44172991809598d8538d29e61b15109cfb479f8d`

These are native replay process captures of the factual ordinary fixture, not additional ordinary browser hands. Across all four records, the actual rendered frames show:

- The table’s $1.63 quote and shared `b→c→Enter` decision popup, with visible highlight/Enter instruction and balance$999 unchanged before confirmation.
- Accepted balance$1,000.63, Active$0, Returned$1.63, Net$0.63; closed H3 Main removed from the active sidebar, and separate CASH OUT receipt with stake$1/net$0.63 readable, including wrapped compact lines.
- Normal opening order J♠→dealer A♠→Q♠; the anonymous dealer back persists through quote selection and acceptance. Dealer8♥ appears later; reduced mode reveals it only with accepted result. No preacceptance frame shows8♥.
- Readable complete compact dealer cards/Journey quote after the spatial-budget correction; money and selected quote remain unclipped at64×22 and132×40. Normal stage uses full cards at wide size; minimum player cards deliberately use compact labels, preserving public identities.
- Restored betting controls and exact final money. Local Repeat then changes only the new book: balance$999.63/Active$1, native Undo returns$1,000.63/Active$0. This separate local edit check is not new browser REBET evidence. No second Cash Out credit or enlarged Returned/Net appears.

Stable accepted-frame windows were checked after the acceptance output settles and before Repeat: 167frames retain the same exact money and no old active H3 Main. Partial PTY output frames at event boundaries are not mistaken for whole atomic draws. Root’s fresh five focused tests additionally check invalidation, overflow and action Repeat; the process scenario itself does not submit a second acceptance.

| Case | Record SHA256 | Frame count | Quote frame/time | Selected popup frame/time | Accepted frame/time | Restored frame/time | First8♥ frame/time |
|---|---|---:|---|---|---|---|---|
| `native-blackjack-cashout-132-normal.json` | `cd1e7adfa2d4a86477ef926f7b3befa68bb41c2528200515b1d875d6e489686a` | 242 | 114/3380ms | 131/3900ms | 137/4070ms | 207/6490ms | 151/4560ms |
| `native-blackjack-cashout-132-reduced.json` | `74aaa9b6c386e4a7cdc5ef312f2db1948980496b6a0a6afd9313f6368f387f33` | 133 | 66/1380ms | 83/1890ms | 91/2070ms | 103/2490ms | 87/2000ms |
| `native-blackjack-cashout-64-normal.json` | `db8608ebb57c5d08c7318497a0c3e7be268504a8051e8147fb0315acbcd40e35` | 246 | 117/3370ms | 133/3890ms | 141/4100ms | 211/6480ms | 155/4580ms |
| `native-blackjack-cashout-64-reduced.json` | `683529c1715d16c3f4c02a9497119ec5bd5b285c5a9fa7e68c0730413c2abf48` | 119 | 56/1370ms | 72/1890ms | 79/2100ms | 90/2480ms | 76/2000ms |

Frame times are terminal-capture observations, not claimed browser animation parity. Normal8♥ first appears4560ms at132wide and4580ms at64compact after the4000ms acceptance; reduced appears2000ms with acceptance. Normal restored frames precede the6600ms Repeat; reduced restored frames precede2600ms. Full process records above retain exact lines and timestamps, so no monetary text was reconstructed for this review.

## Nonblocking visual follow-up and precise admission boundary

The inherited common host/game footer overlap is visible, most obviously at64×22 as `q qF1 games …`; wide mode duplicates the host hints at the right. This is a shared-footer polish issue outside the Cash Out source change. It does not hide dealer faces, quote amount, receipt or money. Record it separately if shared hint composition is revised; it is not silently described as visually perfect.

Normal records also report unrelated `/proc/.../environ` EACCES entries for processes they cannot inspect, while their **owned groups** are verified. This review does not convert those entries into a global process-cleanliness claim. Broader all-game/kernel-PTY campaign admission remains root-owned and was still running at this report update.

For this increment: captured browser witness exists independently; quote/keyboard/settlement specification is mapped; four frozen native replay cases and actual compact correction are verified here; general pricing/full Blackjack parity remain open. No PaperRNG/economics/onchain integration is claimed.
