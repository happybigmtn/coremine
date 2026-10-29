# Mega Ball numbered and single-Mega integration review

Both new receipt fixtures match the actual ordinary GameResult patch streams and the current one-Mega payout calculation. They support a two-line **unboosted** card and a **single-line** card qualified for one Mega multiplier. They do not resolve two-Mega allocation, boosted multiline payouts, or cap behavior. This is an offline read-only review: no browser, Cargo, binary, source, owning-ledger, or Git action was performed.

## Independently checked ordinary authority

The [Mega variants followup](mega-variants-followup.json) preserves the four-round bounded capture, discovery failures and missing branches. I independently verified all eight evidence-file hashes for each relevant round and the actual CDN module bytes: `rngmegabal.f85408b9.js`, SHA256 `7548031dd3f6f7ea9c1d24ac265301580e690d869c0affc5d4cc6ba6bf9110e2`. This is actual iframe/CDN/receipt evidence, not parent launcher or isolated payout analysis.

Round1 uses a split accepted purchase/Play capture (`round-1b` and `round-1c`) after a failed decorative DOM Play locator. It has an evidence gap between recordings; it is **not continuous whole-journey video**. Its draw recording and same-card identity receipts remain valid. Round3 purchase/draw/settlement is one successful ordinary capture. Neither outcome was fabricated.

I reconstructed GameResult `details.game` through its sequential JSON patch batches: **round-1c network event14**, 25 batches, and **round-3 event18**. Initial card grids decode to all ten exact fixture cards in order. The final card identities/order remain the same. The final selected card receipts, lines, gross and GameResolved phase match the reported outcomes below. The final raw drawnBalls array is newest-first; reversing it independently matches each fixture's twenty chronological numbered arrivals. Final powerBalls contains exactly the fixture's one Mega. Raw grids encode numbers/marks in the low byte and a Mega multiplier in the high byte: final Mega13 cells can hold2587 (`10×256 + 27`), and Mega6 cells1293 (`5×256 + 13`). Comparing final `uint16/2` directly to plain card numbers would incorrectly report changed numbers; use `(uint16 & 255)/2` to recover the canonical number and preserve the high byte as reveal metadata. All ten final canonical grids independently match their originals. Initial fixture grids have no future multiplier embedded.

| Fixture | Ordinary round | Start cents | Reserved | Gross | Final | Whole-book net | Accepted receipt balance indices |
|---|---:|---:|---:|---:|---:|---:|---|
| `ordinary-two-line-unboosted-001.json` | 1 | 100000 | 99800 | 120 | 99920 | −80 | round-1c12/13 |
| `ordinary-mega-qualified-single-line-001.json` | 3 | 99760 | 99560 | 120 | 99680 | −80 | round-3 17/22 |

Each exact book is **ten cards ×20 cents =200 cents**. The two independent losing whole-book outcomes return120 cents and lose80 cents. They must not display +$1.20 or +$0.80 as aggregate profit just because selected cards won.

| Book | One-based native card | Receipt line codes | Local line IDs | Exact line numbers (0 = free center) | Mega qualification | Gross cents |
|---|---:|---|---|---|---|---:|
| Unboosted two-line | 6 | R5 + DLR | 4,10 | [6,17,21,33,47]; [1,18,0,32,47] | Mega13×10 is on neither winning line | 100 |
| Unboosted two-line | 7 | DLR | 10 | [1,18,0,40,41] | No winning-line Mega13 | 20 |
| Qualified single-line | 2 | C1 | 5 | [10,5,9,6,1] | Mega6×5 is on this completed line | 100 |
| Qualified single-line | 8 | R2 | 1 | [5,19,28,32,43] | Mega6 is not on this line | 20 |

All other cards have no completed lines and zero gross. Exact return vectors in original card order are **[0,0,0,0,0,100,20,0,0,0]** and **[0,100,0,0,0,0,0,20,0,0]**. The current source calculation [rules.rs:104](../../../src/mega_ball/rules.rs:104) matches these witnesses statically. It pays five times stake for two unboosted lines; one ordinary line returns its stake; one qualified line pays one times stake times its Mega multiplier. This review does not generalize the multiplier to multiple winning lines.

The fixtures at `/tmp/mega-variants-fixtures/` have exact hashes:

- `ordinary-two-line-unboosted-001.json`: `e293ce7fc3ac7fc8a156b1b1758dd3a08b5baed3400accda435ec7de34e7fa5e`
- `ordinary-mega-qualified-single-line-001.json`: `bff309583fc80d0e515327bb3759c76ca8892492a08aaddc0a08595fbd2b8b93`

Their fields match [capture.rs](../../../src/mega_ball/capture.rs:4). The extra evidence_run/driver_status fields are ignored by this deserializer; the root binder must retain external evidence/source hashes rather than assume native loading authenticates provenance. Prior exit0 snapshot loading against binary147a1634 was **load acceptance only**: the generic scene bought one card and refused ten-card Play. It was not native ten-card replay or admission. No Rust validation was executed by this auditor.

## Exact keyboard journey and process proposal

After root copies these bytes into owning fixtures, use `evolution-terminal --replay <fixture> --theme casino`, separately owned config and both **64×22** and **132×40**. Hash the freshly built candidate. Do not inherit the prior loading binary or the Cash Out/Dream candidate as Mega admission.

Mega Ball uses a game-specific price roster with shared chip-popup grammar: **i → 5 → Enter selects $0.20 per card**. `i1` means $0.01, not $0.20, and is disabled in these captured replay configurations. `b → t → Enter` purchases ten cards; `b → p → Enter` confirms Play. A highlighted bundle or Play entry does not debit/start. Start reserves no additional money; the ten-card purchase already reserved200 cents in the native model. The source server debit receipt occurs during StartGame, while its client shows the earlier reserved purchase balance; preserve these boundaries rather than claim server debit at each client purchase click.

| Process time ms | Exact JSON input string | Required behavior |
|---:|---|---|
| 100 | `"i5"` | Price popup highlight, no purchase/debit |
| 200 | `"\r"` | Confirm $0.20 per card, still zero cards/debit |
| 300 | `"bt"` | Highlight ten-card bundle, no debit |
| 400 | `"\r"` | Purchase exact ten recorded cards, reserve $2.00 |
| 550 | `"bp"` | Highlight Play, no new debit/draw |
| 650 | `"\r"` | Start one captured draw, no additional debit |
| 1800 | `"uxr+-5i"` | Local edit probes during draw, no skip/Enter/Space; balance/book unchanged |
| 12800 | `"hhhhhhhhh"` | After settlement, clamp focus to Card1 for the full book inspection |
| 13200,13600,14000,14400,14800,15200,15600,16000,16400 | `"l"` at each event | Visit Cards2 through10 without balance mutation |
| 16900 | `"r"` | Replay refuses a fresh purchase, no debit/RNG fallback |
| 17300 | `" "` | Empty recorded book starts no second round or credit |
| 17800 | `"q"` | Exit normally |

Use existing process capture limits and a timeout of at least20seconds; each event must actually execute, with retained frame timestamps and cleanup evidence. Both fixture books have the same cost and gross, but different initial balances and winning-card placements. `bt\r` must be checked against all ten exact card grids, not merely a ten-card count. A separate unit/render check should establish each highlight's financial inertia; process windows should show these states when available. No additional baseline Enter/Space may be sent during the animation: [app.rs:188](../../../src/mega_ball/app.rs:188) interprets it as skip and immediate settlement, changing the ordinary native pacing test. `m` also changes reduced motion, so it is excluded from baseline probes.

## Public reveal and settlement assertions

The current one-Mega native timing is **20 numbered arrivals ×500ms**, followed by **1250ms for the Mega**, then **600ms impact hold before credit**. Relative to the proposed650ms Play confirmation, nominal process boundaries are first ball1150, twentieth10650, Mega11900, settlement12500ms. These are terminal timing adaptations, not the captured browser's original cadence. Use exact ticks for threshold assertions and actual process windows away from boundaries; scheduler delays must not be interpreted as missing source behavior.

| Process window ms | Required evidence |
|---|---|
| 430–530 | Ten cards, Bet $2.00, correct reserved balance, no public balls |
| 750–1080 | NUMBERED DRAW · 0/20; Mega ?? ×??; no future return/multiplier |
| 10800–11750 | MEGA ARRIVAL · 20/20; exact full numbered sequence; Mega still unknown; reserved balance and Ret/Net zero |
| 12020–12350 | Mega13 ×10 or Mega6 ×5 public; card line completion derives from that public prefix; still reserved balance and no credit |
| 12700–13120 | READY; round1; exact settled totals; full public21-ball sequence |
| After each paging event +80ms through next event−50ms | Correct CARD n/10, exact grid/marks, completed-line count and per-card return; unchanged aggregate balance/Ret/Net |
| 17000–17250 | Repeat refusal message; same cards available for inspection, no purchase/debit |
| 17400–17750 | Still one completed round, exact final totals and public result; no second credit |

The first fixture must finish `Bal $999.20 · Bet $0.00 · Ret $1.20 · Net -$0.80`; the second `Bal $996.80 · Bet $0.00 · Ret $1.20 · Net -$0.80`. Both must show **2 winning cards**. Card6/Card2 return$1.00, Card7/Card8 return$0.20, all other cards return$0.00. Source card numbering in this report is one-based for native `CARD n/10`; receipt indices5/6 and1/7 are zero-based. Do not confuse them.

For the unboosted fixture, Card7's DLR completes at numbered ball10 and Card6's DLR at ball11; its R5 completes at ball16. Consequently Card6 must have two completed lines **before** Mega13 appears and remain unboosted afterward. For the qualified fixture, Card8's R2 completes at numbered ball15, while Card2 C1 is incomplete through all20 numbered balls and completes only when public Mega6 arrives. These decisive prefixes test mark/reveal correctness and distinguish an actual qualifying Mega from a multiplier displayed elsewhere.

At64×22, the card area is seven rows, with only five inner rows, so the card-footer line-count text after the grid is clipped. The right-side pane currently exposes `Card returned`, winning-card count and completed-line count in its first three rows after settlement. Assert those there and all five actual grid rows. A wide-only footer assertion must not be used as compact admission. Future ball numbers are present as unmarked numbers on purchased cards; privacy checks must assert the **revealed ball sequence, actual Mega number/multiplier, paid line state and returned amounts**, not forbid every occurrence of a future ball's digits anywhere.

## Native test scope and remaining gaps

Add a named parameterized ordinary test across these two fixtures, both sizes and normal/reduced modes. Exercise `i5`, `bt`, `bp`, Enter through `TerminalGame::key`, not direct buy/start shortcuts; assert no side effects before confirmation, exact ten recorded grids and per-card20c, whole-book200c debit, no debit at Play, and strict public ball prefixes. A wrong/incomplete ten-card book must not start. Check drawing edit probes preserve state, and that exactly one native settlement/round completes.

Advance normal mode by500ms per numbered ball, then1249→1250ms for the Mega, then599→600ms for credit. Before each threshold, no future Mega or return is public. Render at each decisive line prefix and at the Mega/credit hold boundary. Inspect all ten cards after settlement and compare each return with the authoritative vectors, exact line cells, and aggregate totals. Repeat tick/Enter/Space after completion must not add credit; repeat purchase under a captured replay must be refused, with no RNG fallback. Reduced mode is an explicitly adapted immediate-final test, preserving exact financial results and card accessibility, not an ordinary animation witness.

The ten existing `tests/mega_ball.rs` definitions test older one-card/ten-card fixtures, current privacy, skip/catch-up, and synthetic refusal paths. They do not execute these new witnesses. The old independent return-vector test concerns a different boosted card and must not be relabeled as this capture.

- **P1 line-detail presentation gap:** [ui.rs:176](../../../src/mega_ball/ui.rs:176) shows a per-card return and [ui.rs:186](../../../src/mega_ball/ui.rs:186) a line count, but neither lists R5/DLR/C1/R2, highlights which cells form paid lines, nor explains the Mega qualification. All publicly drawn numbers are marked equally. A player can see two lines and$1.00 without learning which lines paid or why Mega13×10 did not boost them. For a faithful terminal equivalent, add compact line identities and a qualified/unqualified Mega explanation, derived **only from the public prefix**, and verify exact paid cells. Until then, preserve this presentation omission even when totals match.
- **Single-Mega limits remain:** MB-outcome-2-ordinary and MB-outcome-1-one-mega have narrow ordinary witnesses, but MB-outcome-2-one-mega (boosted two-line allocation), MB-outcome-2-two-mega, MB-journey-two-mega and MB-journey-maxpayout500k remain unresolved. Remote prior two-Mega history/help/source support is not an owned settlement. Current rules refuse these unresolved payouts; preserve that boundary instead of inventing a formula or cap allocation.
- **Identity and animation limits:** original server card generation and Mega probability are not established by replaying supplied cards. Variable-cadence normal browser recordings do not admit constant-FPS crispness. No native screenshot or process was executed in this review; compact rendering, line impact, theme contrast and candidate timings remain pending.
- **Provenance:** actual patch receipts and hashes are ordinary evidence; agreement with source here is static inference; native invalid-edit/repeat/skip checks are local tests; reduced motion is deliberate adaptation. No PaperRNG/EDGE/onchain integration is covered.

## Reviewed file identities

| File | SHA256 |
|---|---|
| `src/mega_ball/capture.rs` | `07867c0425426e87bd5fe96d9339c7c419d51cd7a2daf682fac8fa0885df78a5` |
| `src/mega_ball/rules.rs` | `a6593b86605c637c542e0f9d7d6748c2b85bfd6dc8c1098a5df85fcdd7b73718` |
| `src/mega_ball/app.rs` | `64950daf09a577c9ac0e38519e92eb24f45598767655ef57455891a50cd4b138` |
| `src/mega_ball/ui.rs` | `ec0268a696ec135ec838a7c23bb03c557d844c828881f2909aaca2bd87f55a3c` |
| `tests/mega_ball.rs` | `7e84ac956dc4355c6385198c118fa0f92e4f78febc58fb40aa728547e3c1de0c` |
| `mega-variants-followup.json` | `1afc0367bee7e421c15635a3fbadd64e0a1980c113489d80fbda38164a73aee5` |

Source capture evidence and the integration plan are ready. Fixture/native replay tests, packaged candidate admission and line-detail presentation work remain root integration tasks. Two-Mega, boosted multiline and caps remain open; economics remains deferred. Only this authorized review file was written in this slice.

## Independent source-custody and integration addendum

Root has since integrated both byte-identical fixtures, line IDs, completed-line cell backgrounds and public-Mega qualification. The preceding review remains a record of its earlier snapshot; the original P1 omission is now **implemented in source**, with actual colored process verification still pending when this addendum was written. I re-read the new UI and eleventh Mega test without running either. Root reports eleven focused tests passed; this auditor has not independently read a retained execution log for that claim or admitted the candidate.

The source identity is independently captured by the **new** `mega-variants` campaign, not inherited from the old owning manifest. Exact private file:

`research/evidence/catalog-comparison/mega-variants/discovery-3/cdn/7548031dd3f6f7ea9c1d24ac265301580e690d869c0affc5d4cc6ba6bf9110e2.js`

I independently hashed its retained bytes: **613252 bytes**, SHA256 **7548031dd3f6f7ea9c1d24ac265301580e690d869c0affc5d4cc6ba6bf9110e2**. The independently retained [discovery network manifest](../../../research/evidence/catalog-comparison/mega-variants/discovery-3/network.json), SHA256 `6c84bec86de97de075b6569d554dad9c2a38192e1275f1532dcf98906e66e8b7`, contains the actual status200 source entry for `https://static.egcdn.com/frontend/evo/r2/js/rngmegabal.f85408b9.js`, producer `passive Network.getResponseBody`, exact filename/length/hash. That manifest has twelve collected script entries and zero dropped events. The campaign [entry state](../../../research/evidence/catalog-comparison/mega-variants/discovery-3/entry.json) hashes to `ef9f7d6f20f6f10aaa61ff5a36a1ee2e0325a4e9c93c48710a9a04e7be684cc8`, matching the campaign report. Identical bytes to an older module are a verified observation here; no sibling build or unobserved release version is inferred.

New source [ui.rs](../../../src/mega_ball/ui.rs:120) computes completed lines from `public_balls()`, and only qualifies a Mega when its number is in that public prefix **and** on a completed line. It renders R/C/diagonal labels, a qualification label, and `FELT_LIGHT` for exactly completed-line cells; a qualifying Mega cell uses GOLD. This statically preserves the future-Mega boundary. At64×22, the settled side pane's five visible rows now prioritize card return, line IDs, Mega qualification, completed-line count and aggregate winning-card count, which addresses the earlier compact clipping concern for those details. `Mega none` means no qualifying Mega on the selected completed lines, while the machine panel still shows the drawn Mega.

The new named test `ordinary_two_line_and_qualified_line_keyboard_replays_preserve_each_card_receipt` checks both exact fixtures, all ten literal grids/returns, shared chip/bundle/Play confirmation, held-Enter immunity, primary paid-line labels and qualification, both terminal sizes and normal/reduced modes, one-Mega hold-before-credit and exactly-once final accounting. Its buffer assertions are text assertions: it does **not** independently check the colored paid-cell backgrounds, nor select the primary card before Mega to assert absent future qualification or the precise ball10/11/15/16 line prefixes. Those remain narrower color/public-prefix assertions for the actual process or an additional meaningful render check; the passing test must not be described as already proving them.

I reviewed `scripts/bind-numbered-and-line-receipts.py` at SHA256 `d6d25685b542cc96c381403b96c119bda82645f005c391779f2a6763071e5292`. Its fixture hashes/amounts/card indices/return vectors and named-test links match the ordinary authority. Its **only new Mega closure mutations** are `MB-outcome-2-ordinary` and `MB-outcome-1-one-mega`. Inspection of the generated ledger confirms `MB-outcome-2-one-mega`, `MB-outcome-2-two-mega`, `MB-journey-two-mega` and `MB-journey-maxpayout500k` remain open, including guarded payout-policy boundaries. Dream mutations are likewise only the four independently witnessed numbered outcome rows; no multiplier closure is added.

Two metadata conditions were sent to root before final admission:

1. At this binder snapshot, the two newly verified Mega rows retain `source_sha256: null`. Bind the independently verified source SHA above and reference its new discovery manifest/CDN bytes; fixture-only identity is insufficient for source custody.
2. Aggregate Mega completion is hardcoded to `11-focused-tests-and-named-packaged-process-PTY-slices-pass` while the four colored process cases were still pending. Keep process admission explicitly pending until it actually passes, or write that completion only from the successful exact-candidate index. The per-case phrase `packaged admission separately bound` is appropriately narrow; the aggregate must preserve that same boundary. This auditor has not executed the binder or edited its generated ledger.

Current addendum source hashes: UI `8ec145c096dc62562a23a493e32676047a0d9637ea328dd7ca59cd63aeb2b703`; new Mega tests `a9e7dbd894e64a6d7b767b97c568b9c89adc5793c2d192473623c3be357ecdb2`; rules remain `a6593b86605c637c542e0f9d7d6748c2b85bfd6dc8c1098a5df85fcdd7b73718`. Subsequent metadata fixes or native admission need their own narrow evidence update; none changes the preserved two-Mega/boosted-multiline/cap unknowns.

### Binding fixes and CSV reconciliation verified

I independently re-read the final binder snapshot at SHA256 **812bb5e3f0c0d9f497d52fe46bcff67f45a4f3b8a4b691a8d8487adda016671b** and its actual generated ledgers. Both metadata conditions above are corrected: the two new Mega rows now carry the independently captured `source_sha256`7548031d…; aggregate terminal completion says `11-focused-tests-pass; exact current packaged/PTY admission separately bound in ../validation/index.json; full-reference-parity-open`. It no longer claims the pending colored process campaign already passed. Final packaged/color admission remains separate and was not executed or admitted by this auditor.

`coverage.csv` and `coverage.json` have the **same119 unique stable case IDs**, no duplicate or missing row, and **the same18 receipt-supported case IDs**. The precise CSV class split is **11 `bound-normal` plus7 `bound-normal-witness-harness-failed`**, with101open. The seven older ordinary-v3 complete-witness/harness-failure labels remain preserved; this must not be reported as18 clean capture campaigns or18 literal clean-status rows. JSON has18verified/101open, sixteen capture-linked terminal rows and four integrated receipt journeys; the separately listed36discovery requirements remain open. The two new cases alone receive new clean `bound-normal` rows, matching their JSON fixture IDs, named native test and validation boundary.

I checked both formats retain open statuses for `MB-outcome-2-one-mega`, `MB-outcome-2-two-mega`, `MB-journey-two-mega`, and `MB-journey-maxpayout500k`. The binder still targets only `MB-outcome-2-ordinary` and `MB-outcome-1-one-mega`; no broad variant closure was introduced.

Exact reconciled output hashes: JSON **e735dc66820f3345995607f4b623b6d4b56f72092ded7ec2feb2b5fac588eaeb**; CSV **095532558107867c459199f14cd091cba9028f06711226afcef72fd28e492214**; public projections **9d41a809ddd67142155cbf1452407201ea3abbd630bf98e470c12fd63e107d9a**. These bind the metadata review snapshot; a successful later validation index can bind packaged/color completion separately. No browser/Cargo/source/Git or owning-ledger edit was performed during this reconciliation.
