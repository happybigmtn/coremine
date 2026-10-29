# Mega Ball terminal requirements

> **AUTHORED economic rules — do not revert to capture.** Two-Mega (higher multiplier applies), whole-card boost, pro-rata $500,000 cap division and the $10,000 per-player round stake limit (`MAX_ROUND_STAKE`) belong to the economics lane (`mega-ball-authored-v1`, [ECONOMY.md §4 Mega Ball](../../../docs/ECONOMY.md#mega-ball)). They keep every book's house edge ≤5%; `scripts/economic-guard` fails if they change.

| Requirement | Evidence | Terminal equivalent | Verification and remaining gap |
| --- | --- | --- | --- |
| Buy an exact bundle and debit its cost | ordinary-v4: one card; v3: ten cards | b opens bundle menu; o/t/f/h highlights 1/10/25/100; Enter commits | Exact cents and contextual confirmation tested; native 25/100-card purchases remain open |
| Per-card price and total | Accepted 20c; native min/max and declared stake roster | i opens shared stake selector; 1..7 direct presets; +/− adjusts price for the whole purchased book | Repricing/refund conservation tested locally; native repricing, hidden presets and affordability receipts remain open |
| Fresh independent grids | Same-game GenerateCards, StartGame and GameResult | Independent 5×5 cards, free center, ←/→ pages every card | Columns and patterns tested; server card-generation distribution is an original local approximation |
| Undo, clear and repeat | Native visible controls and full-client methods | u/x/r and contextual eligibility | Local refunds tested; ordinary native control receipts remain open. Completed fixture replay disables a second round |
| Twenty numbered draws | ordinary-v4 continuous 601-frame baseline | Sequential number arrivals, exact cell marks and prefix-derived line counts | Public prefix and final normal/reduced parity tested; precise browser timing remains open |
| Mega qualification and independent payouts | v3: boosted R2 returns 200c; another card's ordinary C4 stays 20c | Mega number/multiplier reveal; qualification requires its number on a completed line | Named ten-card fixture test reconciles gross 220c. Two Mega Balls and boosted multi-line allocation remain unresolved |
| Settlement and restored controls | v4: loss/999.80/total 0; v3: win/1000.20/LAST WIN 2.20 | Retain final cards, marks and selected-card returns; clear active purchases and dismiss stale bet popup | Receipt reconciliation, catchup and skip-once tests pass. Final candidate named packaged replay/process/PTY slices pass; full reference parity remains open |
| Legible portfolios | Native maximum 400; actual ten-card purchase | One readable selected card, count, stakes and aggregate book; ←/→ reaches all 400 | Synthetic paging/refund and privacy renders at 64×22, 80×24 and 120×36 pass. Final built-binary 64×22 arrival/settled previews show legible cards, money and paging/motion hints; ordinary 25/100/400-card purchase journeys remain open |

Future numbers, multiplier values, marks, winning-line counts, returns and credited balances remain private until their public arrival or settlement. Known purchased card grids are public. Card purchasing, limits and payout policy stay in this pack; the shared host owns menus, theme, session selection and the event clock.

## Deliberate terminal adaptations

Normal motion uses 500ms numbered arrivals, a 1250ms Mega arrival interval, a localized 240ms gold fade and a 600ms visible Mega impact hold before settlement. These are original terminal durations, not measurements of the native table. Elapsed-time catchup consumes every due transition. Space/Enter skips an active reveal, and enabling reduced motion during a reveal skips to the same final state. Repeated state-changing keys and release events are ignored; Left/Right repeat supports portfolio navigation. Reduced mode resolves the recorded/local sequence atomically with identical arithmetic.

New purchases reset the active machine's visible count and hide the previous Mega beside fresh unmarked cards. Historical returned-money totals remain last-result information. A settled phase dismisses a stale bet menu. An unresolved payout shows SETTLEMENT PENDING, preserves its reserved stake and blocks financial mutation. No inferred cap allocation, combined-Mega cap or fabricated zero payout replaces unresolved mathematics.

Paging replaces the native panorama of many miniature cards. A single-line keyboard footer exposes buy, stake, play/skip, paging, edit and motion controls; the host retains F1/F3/q hints. The final built-binary 64×22 preview confirms that the footer fits and paging/motion hints are readable. Native offer-before-number timing is simplified into one terminal Mega arrival.

## Explicit omissions

Expected-next-number/money-ball forecasts, automatic sorting at 7/13/17/20, card regeneration, autoplay/speed, drawer/settings/audio controls, recent-multiplier history, and independently timed offer-before-number stages remain open. Native two through six-or-more line receipts, two Mega Balls, boosted multi-line payouts and cap allocation require ordinary evidence. Exposed help and static methods do not close those cases. An implemented menu or synthetic test does not establish complete reference fidelity.

## Additional ordinary line receipts

[The four-round follow-up](../../validation/catalog-comparison/mega-variants-followup.json) yields byte-identical unboosted two-line and Mega-qualified single-line fixtures. A ten-card20c book debits200c and returns120c from two separate winning cards, net−80c. The first fixture's Card6 completesR5/DLR withoutMega qualification and returns100c, whileCard7DLR returns20c. The second fixture's Card2C1 contains publicMega6×5 and returns100c; Card8R2 independently returns20c. General boosted multi-line allocation, two-Mega and caps remain unresolved and refused by the local model.

Native details name completed rowsR1..R5, columnsC1..C5 and diagonalsDLR/DRL, highlight their public completed cells, and show a qualified Mega only after its number arrives publicly. Selecting another card shows that card's exact gross and line names. Main numbered draws, Mega reveal/hold, aggregate credit and restored controls remain separate phases. Tests page all10 cards and distinguish individual100c/20c from aggregate120c; new packaged scenarios verify both supported sizes. Exact source color/physics/timing and advanced sort/filter interaction remain open.

## Implemented visual corrective successor

[The corrective mapping and actual candidate admission](../../../docs/visual-parity-corrections.md) implements the named source/native audit failures for this pack. Target layout, public reveal/accounting boundaries, actual packaged validation and deliberate adaptations are recorded separately from remaining full fidelity and unseen payout branches. No source variant or engine authority is inherited from a sibling pack.

## 2026-10-14 bounded offer and portfolio increment — source ready, unvalidated

The retained ordinary `mega-variants/round-3` frames00102→00103 show a5× offer
with no number, then public6, its grid marks and the qualifiedC1 line. Original
receipt patches21/22 separately add `{ball:null,multiplier:5}` and supply6.
Round1's ordinary unboosted Card6 R5/DLR remains distinct from a Mega hit elsewhere
on a card. Full provenance, actual reviewed source/native frames, source ranges,
clock distinctions and sampling gaps are retained privately in
`research/evidence/mega-ball/tmux-20261014-fidelity/review-index.json` and
`scene-review.md`. This is manual source inspection plus retained ordinary
witnesses, not a new REA analysis graph or a new browser campaign.

The local public presentation now exposes the offered multiplier600ms into the
existing1250ms Mega wait while retaining the original number boundary and600ms
post-number settlement hold. This is compressed terminal timing. The offer does
not mark cells, qualify lines, display a card receipt or credit the wallet.
Revealed numbers drive marks; only completed lines containing a revealed Mega
receive Mega qualification. The number and its marks remain one public state
boundary, with an affected-cell impact instead of a machine-wide fade. Wide
cards use larger original outlined cells; compact cards retain all25 values.
Completed lines and Mega-qualified cells have distinct persistent emphasis.

Play preserves the selected purchase index. Arrow/vim navigation remains;
Home/End select the first/last card, and `n` cycles only cards with already public
completed lines. It leaves focus unchanged when none exist. A wide portfolio
lists stable purchase indices, public line names, qualification and, after actual
local settlement, per-card returns. The reference promotes/reorders winners;
this terminal keeps identities/order fixed and provides explicit navigation.
Every existing stake, bundle and mixed portfolio remains supported.

Source frames00105/00106 show wallet credit before the later winning-card
promotion/result display. The local credit/restored-controls boundary is
unchanged in this increment; no effect completion acquires accounting authority.
That credit/controls choreography remains a deliberate predecessor adaptation,
not established parity. Two-Mega, boosted multiline and capped allocation settle
under the AUTHORED `mega-ball-authored-v1` model (not recovered Evolution rules). Native shape/contrast/motion and
size/reduced-motion/critical-resize acceptance await root's coherent Cargo run
and an exact successor binary. No prior native screenshot validates this source.
