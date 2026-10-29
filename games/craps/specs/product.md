# First Person Craps: evidence-backed product specification

Status: partial reconstruction specification, configuration `craps.us-ny.en-GB.usd.rngcraps-795c3bbe`, 2026-10-12. Stage one uses local play money. No server RNG or production settlement has been recovered. [Coverage ledger](../coverage.json) is the per-case authority; [observations](../observations.json) and [source manifest](../source-manifest.json) retain evidence links. An observed tutorial rule is not an ordinary-game settlement witness.

The separately loaded `rngcraps.6bbff499` USD build has an [independent ledger](../coverage-6bbff499.json) and [ordinary two-round evidence](../../validation/catalog-comparison/craps-contract-travel.md). Exact locale/jurisdiction and unobserved rules are not inherited. This witness establishes Pass8, interactive attached PassOdds50, simultaneous Come5/DC5 travel, distinct tablepoint8, neutral held principal/odds, late wallet and restored controls. The terminal must preserve those identities and show empty6:5/3:2/2:3 odds affordances before attachment. Only the ten explicitly bound placement/hold/travel rows close; resolving payouts, broader controls and full-build fidelity remain open.

The [ordinary four-round follow-up](../../validation/catalog-comparison/craps-odds-resolution.md) independently establishes Pass4, attached odds50, neutral10/11 and point4 win with literal base gross100/odds gross150, final public/server wallet100150 and empty surviving book. After the win the footer changes TOTAL BET to LAST WIN250; terminal active stake must remain0 while the receipt shows250. Betting controls return, with Roll disabled on the empty book. Six additional named rows close (16/1325); the fractional-win requirement stays open because2:1 on integer cents has no fractional return. All other parent/point and control outcomes require separate witnesses.

## Evidence and requirement conventions

`REQ.<target>.<branch>` maps directly to the matching ledger case(s). Each case distinguishes observation mode, closure, actual outcome, source digest, REA evidence IDs, raw path and remaining question. `craps.win.6.discover-enabled.tutorial`, for example, verifies selection of Win 6 and the displayed rule; `craps.win.6.matching-total.normal-demo` remains a separate settlement obligation. Project review and synthetic tests do not constitute REA reconstruction certification.

The actual client bundle is `rngcraps.795c3bbe.js`, SHA-256 `18fef90dfef183f540e76424314459e6d52db77aa768ef6ae383fe010df20332`. REA inspection `ev_dc4199521399eb5f0248539cde895c8c75e7154b212a3b98917fee3a2f12bf05` captured two game frames and 28 included script sources, including CDN bytes. The exported source manifest links back to that inspection. Whole-application analysis failed; module 14739 payout analysis `ev_23462567a4a8b0531d8589f592b709dcc9a431aae4f96e4ca744aef82954f9d7` is partial static inference with unresolved imports. Observation starts at attachment, so earlier requests and excluded workers are not covered.

## Journey and screens

| Requirement group | Behavior and evidence | Remaining capture |
| --- | --- | --- |
| `journey.consent/age-gate/launch` | Public product page → consent → visible 21+ confirmation → Launch game → demo wrapper/game. Earlier browser screenshots retain this route. Desktop embeds an iframe; mobile opens a wrapper. Launcher source confirms distinct routes. | Retain one continuous fresh gate-to-ready recording through the supported route; re-entry with saved consent. |
| `journey.loading/fresh-state` | Loading splash → 3D room → table. New demos display $1,000 and a seeded roll history; point can be ON or OFF. Ordinary OFF startup is visible in `normal-entry-v2/placed-state.png`. | Determine which settings persist by profile and which state is server initialized. |
| `journey.tutorial-enter/tutorial-exit` | Craps menu → Learn Craps → welcome overlay → fixed close table camera → choose a bet → rule/payout panel. All 28 base targets are independently verified in `tutorial-roster-v1`. Close first dismisses the selected hint; closing with no selected bet returns to the previous game mode. | Controlled tutorial outcome chooser was not discovered in this build. Do not infer it from shared translation strings. |
| `journey.help-enter-exit` | Help, settings, volume, fullscreen and limits controls are exposed. | Open every panel, record scrolling/rules and exact settings, then verify return state. |
| `journey.session-expiry/expired-relaunch` | Inactivity pause can intercept input; clicking its resume layer restored play in `tutorial-entry-v4`. Longer inactivity produces SESSION EXPIRED. Earlier session/authentication failures are retained. | Verify active contracts/accounting through re-entry; do not treat expiry as an automatic refund. |
| `journey.leave-active-wagers/go-live-affordance` | Official description advertises Go Live. Client strings contain multiple leave/settlement/refund policies. | Observe the enabled leave dialog and actual demo disposition. Go Live is an external transition; no funded play is part of this study. |

The room camera, close betting camera, selected-bet tutorial camera and throw/reveal camera are separate visual states. Ordinary camera motion changes canvas targeting. Coordinates must be acquired from the current scene, then corroborated by tooltip/chip identity and exact stake changes. Tutorial coordinates cannot alone certify an ordinary placement.

## Wager inventory and economics

All 28 base target labels, descriptions and displayed combinations were observed through the exposed tutorial. In-game limits and payout rows were captured. The following ratios are **net profit per stake**, not gross returns. Ordinary fractional rounding, caps across multiple contracts and several settings are still open.

| Targets | Winning rule hypothesis, corroborated by displayed tutorial | Profit | Per-spot range shown |
| --- | --- | --- | --- |
| Pass Line | Opening 7/11 win, 2/3/12 lose; otherwise own point 4/5/6/8/9/10; point before 7 wins | 1:1 | $0.50–5,000 |
| Don't Pass | Opening 2/3 win, 12 push, 7/11 lose; otherwise own point; 7 before point wins | 1:1 | $0.50–5,000 |
| Come / Don't Come | Same opening branches, followed by individual points independently of table point | 1:1 | $0.50–5,000 |
| Win 4 / 10 | Target before 7 | 9:5 | $0.50–2,500 |
| Win 5 / 9 | Target before 7 | 7:5 | $0.50–2,500 |
| Win 6 / 8 | Target before 7 | 7:6 | $0.50–5,000 |
| Lose 4 / 10 | 7 before target | 5:11 | $0.50–5,000 |
| Lose 5 / 9 | 7 before target | 5:8 | $0.50–5,000 |
| Lose 6 / 8 | 7 before target | 4:5 | $0.50–5,000 |
| Hard 4 / 10 | Matching doubles before matching easy total or 7 | 7:1 | $0.50–1,000 |
| Hard 6 / 8 | Matching doubles before matching easy total or 7 | 9:1 | $0.50–1,000 |
| Field | 2/3/4/9/10/11/12 win; other totals lose | 1:1; 2/12 2:1 | $0.50–2,500 |
| Seven | 7 on next throw | 4:1 | $0.50–1,000 |
| Craps | 2/3/12 on next throw | 7:1 | $0.50–1,000 |
| Crap 2 / Crap 12 | Named next total | 30:1 | $0.50–500 |
| Crap 3 / Eleven | Named next total | 15:1 | $0.50–500 |
| C · E | 2/3/12 or 11 on next throw | Craps 3:1; Eleven 7:1 on combined stake | $0.50–1,000 |

Requirements: all `pass`, `dont-pass`, `come`, `dont-come`, `win.N`, `lose.N`, `hardway.N`, `field`, `seven`, `craps`, `two`, `three`, `eleven`, `twelve`, `ce` rows. Every numbered family is expanded independently. A shared ratio does not close another number's placement, transition or animation.

Attached odds expand to 24 parent/own-point targets: four parent families × six own points. Displayed take odds are 2:1 for 4/10, 3:2 for 5/9, 6:5 for 6/8; lay odds are 1:2, 2:3, 5:6 respectively. The displayed cap is the parent's stake (1×). Requirements `odds.<parent>.<point>.*` cover eligibility, attach/remove, cap, minimum, fractional settlement, parent dependency, persistence and off states. These are not 24 observed ordinary odds placements.

## State and legal actions

Maintain a table point and an own point per line/come contract. Several Come contracts may have different own points while a new Come wager is still in its opening phase. Preserve wager identity through travel; attach odds to that identity. A table point made does not by itself settle every Come contract.

The stage-one model uses these explicit hypotheses: Pass/Don't Pass opens only at table OFF; Come/Don't Come opens only at table ON. Established Pass/Come bases remain locked, while their odds can be removed. Editable wagers can be refunded before throwing. Dark-base removal and exact browser refund/leave policy remain unresolved. The ledger requires ordinary legal/illegal phase witnesses and every own-point transition before calling these policies matched.

A throw has betting → submitted/locked → shooting → public dice revealed → wagers resolved/traveled/waiting/off → table point updated → accounting displayed → betting restored. Several visual effects may overlap. Lock scope and order must be measured from actual motion/control frames, not inferred from an awaited timeout. A round completes only when fresh dice/history identity and restored controls are both witnessed.

Ordinary witnesses now include `normal-core-seven-v3` and `normal-roster-reconciled-v7`. The first debits Seven $0.50 and loses on fresh dice [1,4], restoring $999.50 balance and zero active stake. The second verifies 26 named placements independently, debiting $13 to balance $987. With During Come Out explicitly enabled, the same fresh total5 loses eight $0.50 propositions and restores $9 of surviving wagers. Native initial state reports the setting false before enabling; previous visual checkbox impressions do not establish a default. Win5 and Lose5 survive the matching result while this off setting is active. Other working branches remain open.

At reveal the mixed browser TOTAL BET briefly reads zero before returning to nine when betting is restored. Do not infer full settlement from that transient label. Current outcome comes from received `craps.state result.value` and current header SVG dice, with a changed native round identity: the first textual history value is the previous result. Each projection retains continuous frame timestamps, action receipts, final state hashes and loaded CDN source identity. The collected main bundle matches the original REA source hash exactly.

## Betting controls, modes and previews

Captured chips: $0.50, $1, $2, $5, $25, $100, $500. Undo, double/repeat and Roll controls appear at the table. Their DOM can remain mounted while visually occluded; existence in accessibility text is insufficient proof that an action is enabled. Additional decrement/clear/custom amount controls are discovery obligations, not assumed browser features.

Full mode displays the 28 base targets. Easy mode exposes the Win numbers and one-roll selections; exact treatment of all existing full-mode contracts is an ordinary capture obligation. The menu exposes Keep Winning Bets, Shoot dice, For next roll only (a displayed quota of 10), During Come Out and Learn Craps. Determine defaults, persistence, eligible wager families, odds inclusion, quota replenishment and failed-toggle behavior separately. A local one-roll off toggle does not establish the browser's quota policy.

My Numbers contains 2..12, contextual possible net values, and click-to-bet grouping. Static routing includes Field/propositions, Win/Lose, conditional line wagers and eligible attached odds. Hardway outcomes depend on dice pairs. Requirements `my-numbers.N.*` expand every total for grouping, preview math, hard/easy behavior, odds eligibility and rejection. Treat preview labels separately from settled net profit.

## Accounting and unresolved questions

The [ordinary mixed standing-wager successor](../../validation/catalog-comparison/craps-mixed-wait.md)
binds five independent $0.50 reservations to three fresh rounds on build `6bbff499`.
Win 4, Win 6, Lose 5 and Hard 8 are OFF during come-out 6; Pass establishes 6.
Later 2 and 12 preserve all five stakes, $997.50 balance and $2.50 active.
Matching Win 6 OFF is observed; other matching OFF outcomes are not inferred.
This prefix does not resolve the ticket or qualify positive board payouts,
setting changes or amount boundaries. Eleven scoped ledger rows close with exact
source and terminal evidence; other behavioral groups remain open.

Always distinguish available balance, base stake, attached odds, total active stake, gross returned amount, net profit/loss and unresolved stake. During a local roll, `balance_after + unresolved_stake_after = balance_before + unresolved_stake_before + net` is a useful conservation check. It does not prove server rounding.

The demo rehearsal currently floors each fractional profit to cents. This is a local policy, not a recovered server rule. Capture $0.50 and nondivisible stakes for Win 6/8, every Lose ratio and attached odds; compare per-wager, aggregate and display rounding. Also resolve default come-out working behavior, retained winner identity, point-contract edits, concurrent opposing wagers, leave refunds and restored session balances.

## Motion requirements

`animation.*` rows require continuous timestamped frames (or video), action alignment, current scene/canvas geometry, input lock and final accounting. Baseline recordings use no-preference reduced motion, normal service workers, no precise V8 coverage and variable-rate CDP screencast frames with actual timestamps/hashes. REA screenshots anchor semantic before/after states. Recorder overhead and attachment gaps remain explicit; no measured parity duration is claimed yet.

Chip placement/removal, close camera motion, tutorial transitions, automatic/manual shooting, ordinary result, point made, seven-out, travel, win/loss/payout motion, balance update, resize, skip and reduced-motion cases each need witnesses. The failed ordinary coordinate batch is retained; it cannot certify all intended target placements.

The [independent opposing-odds witness](../../validation/catalog-comparison/craps-dual-odds.md) binds Come/DC50c travel5 while table5→OFF, separately attached Come5/DC5 odds50, tableOFF→9 and neutral11/4, then ownpoint5 with Come gross100+125 and both DC components lost. Aggregate net25/final server wallet100025 reconcile. The final visible wallet still99900 after server version9, so full visible settlement/restoration remains open. Distinguish pending stake reservations, submitted server debits, component receipts, surviving book, LAST WIN and later versioned wallet updates. No losing lay book can qualify winning lay rounding; no point5 attachment qualifies other scenes or points. See the successor requirement/evidence/native mapping and the independent newer-build ledger.

2026-10-13 ordinary mixed total11 follow-up: [source and native mapping](../../validation/catalog-comparison/craps-core-mixed-11.md) binds independent Seven50/Craps50/Field50 debits, fresh5+6, Field gross100 plus two losses, final99950 wallet, emptybook and LASTWIN100 receipt. Keyboard replay and localized chip checks pass64/132 normal/reduced on the unchanged admitted binary. The source winner plate celebrates a100c gross return despite overall-50c net; native foreground emphasis and motion remain open. Compact pagination and a wideField duplicate-final-zero visual defect are explicit. Source Repeat was restored but not operated; local Rebet/Undo checks remain separate. Six newer-build rows close without historical inheritance;28/1325 ordinary verified,1297open.

## Ordinary working mixed ticket successor

The [source/native interaction map](../../validation/catalog-comparison/craps-working-mixed.md)
binds normal-play working switch operations, five individual 50¢ wagers and a
complete 9→6→7 ticket. Win6 raw $1.0833 credits $1.08; Lose5 raw $0.8125 credits
$0.81. Final cash $999.39, empty book and restored controls are witnessed.
These credits qualify the recorded stakes only. The independent 6bbff499 ledger
now has 63 verified / 1,325 rows; defaults/persistence, other branches and full
visual parity stay open. Historical evidence does not transfer across builds.
