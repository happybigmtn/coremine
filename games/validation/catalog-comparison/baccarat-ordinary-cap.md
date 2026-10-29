# Ordinary Baccarat half-cap settlement

Primary-agent capture and review, 2026-10-13. [The evidence index](baccarat-ordinary-cap-evidence.json) binds the actual nested game iframe, CDN bytes, submitted wager book, result and timestamped frames. Installed REA 6.2 schemas remain separate from 6.4 source documentation. Canvas input and recording use the companion browser driver; this is not an executed REA browser scenario.

The successful `baccarat-cap-ordinary-v4` campaign uses one owned Chromium 151 profile on port 9362, normal motion and ordinary authorized demo input. Passive CDP records network messages, DOM snapshots and sampled frames; there are no timer, balance, outcome, RNG or response patches. All 279 frame hashes and 21 source records (18 distinct files) were rechecked. The loaded game script is `rngbaccara.regular.52e67a61.js`, SHA256 `b186f40e14e24c30312ebe43bbdf1acea58c9e93a6370a00952bb36afde95dd1`. Source capture does not prove complete module execution or server behavior.

## Ordinary accounting contract

Commission shoe A starts at round 9 with 357 cards remaining and $1,000 available. Its supplied Perfect Pair limit is $0.50–$100 and main-stake coefficient 0.5. A SuperSix coefficient in the setup does not enable that target on Commission tables.

| Boundary | Ordinary evidence | Terminal mapping |
| --- | --- | --- |
| Select chip and Player | Explicit $1 selection; Player increment $1; balance $999, active $1 | `b`, `p`, Enter; shared chip selector and Player region |
| Add Perfect Pair | Nominal $1 click becomes $0.50; tooltip “Exceeds half of the main bet”; balance $998.50, active $1.50 | `b`, `pf` previews +$0.50 of $1 before Enter; reserve effective cents once |
| Submit | Network index 34 `PlayGame` contains Player $1 and PerfectPair $0.50, shoe A | Space requires the exact captured mixed book and supplied policy; no filter/refund in this branch |
| Reveal | Index 40 result: Player 7♣, 5♣, J♦ = 2; Banker 9♦, 7♠ = 6; Banker wins, not natural | Public backs, four initial faces, then Player third card and result; terminal timing is deliberately compressed |
| Settle | Both payouts $0; net −$1.50; balance $998.50; round 10; 352 cards remaining | Two separate receipt rows, once-only settlement and five-card count update |
| Restore | Final DOM and frame 278 show enabled, in-view REBET, total $0, balance $998.50 | Betting controls and read-only `v` receipt; subsequent native Repeat/Undo are separately synthetic |

The first restoration predicate detects REBET while the footer is still entering from below the viewport. Its snapshot alone is insufficient for visible-controls closure. `final-observed-state.json` confirms the control at y752.75–824.75 inside the canvas and frame 278 actually shows REBET. The retained record covers the later visible state; future drivers should gate the whole control rectangle inside the scene.

The paid journey lasts 47.205 seconds through the first restoration predicate, with the final visual checkpoint about one second later. Across the full recording, median frame spacing is 144.637 ms and the maximum gap is 1,030.496 ms. From before-main through the first restored predicate, 88 frames have median spacing 256.319 ms and maximum gap 585.338 ms. Frame 200 shows both chips at their named regions and the cap tooltip; 249 shows Player's first revealed card with three backs; 278 shows round 10 and restored REBET. These checkpoints establish reveal order and visible state, not exact animation timing or a fixed frame-rate video.

## Preserved qualification failures

`baccarat-frame-binding-v1` retains 1,298 frames, nested-frame/context probes and actual CDN bytes, but no paid submission or result. Two nested `/frontend/evo/r2/` frames share the route; the outer default context is a wrapper and the inner context owns the game canvas. Joined-table DOM identity can persist while the visible camera becomes idle. Source screensaver paths are corroborating static evidence, not proof of every earlier failure's cause. A late ordinary focus/resume attempt remains bounded by the original deadline.

`baccarat-cap-ordinary-v3` retains 202 frames and fails its intended $500 Player debit predicate. It assumed a denomination while the footer was still entering and the demo toast remained. No `PlayGame` or `GameResult` exists, and no final DOM snapshot proves a zero-debit claim. The successful v4 instead dismisses the toast, waits for the chip footer to enter the scene, explicitly selects $1, and checks each bet's debit before submission. All three owned ports were rechecked closed; other profiles were untouched.

## Coverage and uncertainty

This witness closes only Commission Player mixed wagering, Perfect Pair placement/loss/mixed wagering and Player-only third-card behavior. The older single-Player journey remains the authority for ordinary Repeat/Undo. Aged below-minimum filtering/refunds, minimum rejection, maximum boundaries, zero-main dependency rejection, partial Double, free-hand Repeat, dynamic policy updates, No Commission and all other configurations remain open. Full table geometry, roads and source animation cadence remain partial.

The [schema-2 fixture](../../baccarat/fixtures/ordinary-player-perfect-pair-clipped-loss.json) validates placement stages, submitted identity, per-wager returns, fresh round and shoe-card transition before replay. Schema-1 Player fixtures retain their existing file format. Neither fixture carries production settlement authority.
