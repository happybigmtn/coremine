The latest [ordinary dark-side odds mapping](../../validation/catalog-comparison/craps-dark-odds.md)
adds source-bound DP8 travel/neutral/loss and DP6 fractional seven-out credit,
with independently moving base and odds returns. Raw$0.9167 and actual91c credit
remain distinct; other rounding policies and full visual fidelity stay open.

The newer [5ddb7a72 capture follow-up](../../validation/catalog-comparison/craps-keep-winners-pose-followup.json)
binds actual iframe/CDN bytes, an observed Keep Winning Bets setting and a failed
first Win4 acknowledgement. It contains no paid roll or settlement. Its separate
[partial ledger](../coverage-5ddb7a72.json) leaves five selected obligations open;
the full enabled roster is unestablished and older-build closures are unchanged.
Root reviewed the changed 3D camera pose: identical canvas bounds and a ready
footer do not authorize stale board coordinates. No terminal parity follows.

# Native terminal specification and implemented slice

The latest [receipt-driven collection mapping](../../../docs/craps-chip-collection.md)
links ordinary Field11 motion to on-board return/loss chips, separate attached-odds
origins, surviving-wager preservation, cancellation and readable collection lanes.
Actual REA6.2 PTY/cell comparisons qualify the named slice; source Field flash,
physical dice/camera motion, exact cadence and full visual reconstruction stay open.

The native terminal uses original cell graphics, Ratatui 0.30.2, Crossterm 0.29.0 and TachyonFX 0.25.2, with a pinned lockfile and Rust 1.94.1. It has no runtime dependency on Evolution scripts or images. Current implementation is a playable **offline rehearsal**, with rule assumptions identified in [product.md](product.md). Complete browser equivalence remains open in [coverage.json](../coverage.json).

## Layout and interaction

| Profile | Presentation |
| --- | --- |
| Full, ≥110×36 | Identity/mode/balance/active stake header; newest-first history; dice stage with table point and gross/net result; flattened number/Win/Lose/Come/Field/line table; hardways/propositions; My Numbers rail; selected-bet explanation; chips and controls |
| Compact, ≥64×22 | Status/dice stage; four-column paginated bet grid centered on selected page; selected-bet detail; controls as text; contracts in overlay |
| Smaller | Resize instructions and exit controls. No overflowing or invisible actionable table. |

Normal review size is 132×40. All 28 bets must remain reachable by Tab/Shift-Tab; arrows move spatially on the visible table. Enter/+ places the selected chip. 1..7 or brackets select chips; space rolls/skips; u undoes; d doubles; r repeats eligible bets; c clears removable wagers; x removes the selected wager; o opens contracts/odds; m toggles mode; l learns; s opens settings; ? opens help; q/Ctrl-C exits. Mouse left activates a visible target, right removes, wheel selects chips. Overlay input cannot place hidden table wagers.

The suite's shared bet popup opens with `b`: `p` highlights Pass, `dp` Don't Pass, `c` Come, `dc` Don't Come, `wN`/`lN` numbered Win/Lose and `hN` Hardways. Enter places one chip after fresh legality checks. `i` uses the identical shared chip menu as Baccarat. Focus preserves the selected bet/chip, mnemonic typing makes no debit, and repeated Enter events cannot add chips after confirmation. F1 pauses the local presentation while the game selector is open. `v` shows stake, attached odds, gross return and net per resolved contract.

Contract overlay preserves own-point identity, base/odds amounts, selection and scrolling. Enter adds one selected chip of odds, capped at the base stake. Established light-side contracts show their removal restriction. Clear refunds removable bases and all odds while leaving locked bases. Number-group edits and double/repeat are atomic and undoable. These policies are local until their browser cases close.

Selected state uses a gold border; active stake uses a green border and exact amount. Dark-side text is red. Loss/win and OFF/ON are spelled out; color alone is insufficient. Dice use original pips with stable numeric totals. History retains up to 100 local throws. Learning selects totals/doubles and can follow a line's own point through consecutive hypothetical throws without changing the active book.

## Effects and authority

Shared [shell.rs](../../../src/shell.rs) owns raw mode, alternate screen, mouse capture, monotonic event clock, resize routing, interrupt handling and restoration. It contains no Craps rules. The game pack owns typed bets/contracts/actions and provides its rendering/input handlers. [view.rs](../../../src/craps/view.rs) is the current renderer snapshot; it remains Evolution-shaped and needs a proper engine adapter for stage two.

The local throw selects dice once at submission, shows cosmetic motion until 1,000 ms, publicly reveals, settles at 1,400 ms, then restores betting at 2,400 ms. These durations are **terminal design choices**, not measured Evolution durations. TachyonFX sweep/fade is bounded to the dice region; resize cancels effects without changing the roll. Reduced motion and skip settle the same selected dice once. Keyboard and mouse cannot edit bets while a throw is running.

Ordinary one-roll results, line travel, per-contract odds and mixed outcomes are modeled. Exposed browser manual shooting, quota of 10 sit-outs, exact retained-winner/working defaults, full help content, authenticated recovery, custom amount entry and complete per-wager movement effects are still gaps. The terminal has no browser age gate or Go Live portal because it launches an explicitly local play-money study; those are deliberate translation decisions, not parity claims.

## Validation contract

[Journey tests](../../../tests/journeys.rs) cover independent own points, all line/point paths, all 36 dice pairs for one-roll propositions, hard/easy distinctions, Field/C·E economics, atomic edit failures, locked clear, local off/retention/rounding policy, mixed accounting, animation equivalence and every bet's keyboard reachability across five dimensions.

REA process scenarios drive the actual binary with key/mouse bytes, resize during a throw, compact/reduced-motion controls, small-terminal interrupt and exit. Complete REA JSON stays private and is indexed by digest/evidence ID. An independent PTY check compares kernel `termios` before/after and validates alternate-screen and mouse cleanup for q, Ctrl-C, SIGINT and SIGTERM. No browser coverage is closed by these checks.

Visual acceptance: accurate public state, readable exact stakes, visible own/table points, usable focus and compact fallback, stable final dice, distinct gross/net accounting and no future outcome disclosure. Cross-medium pixel equality is not a requirement. Actual buffer SVG/TXT exports and PTY rendered state serve different validation purposes; SVG fixture images do not prove keyboard behavior.

The ordinary Seven-loss fixture and mixed 26-target fixture drive native input and compare actual captured accounting. In the latter, eight proposition losses leave $9 active and $987 available after a fresh total 5. The terminal preserves this active book during reveal; the browser's transient TOTAL BET zero is deliberately translated instead of treated as settlement. [Interaction map](interaction-map.json) records implemented, adapted and omitted captured behavior. Final validation is bound in the [suite index](../../validation/index.json).


The independently captured Come11 journey starts at balance99950c with Pass50c held at point8. Come/DC each debit50c, fresh [5,6] returns100c for Come and0 for DC; Pass remains held, final balance99950c/active50c, controls observed restored. Schema2 replay initializes that recorded held book directly and checks individual outcomes as well as aggregate accounting. Its native journey test passed; own-point travel was not observed. A separate Pass odds attachment was received, but the following seven-out has conflicting late server-demo and final UI credits; [that discrepancy](../parallel-passodds-discrepancy.json) stays unresolved and does not close settlement.

The compact terminal deliberately shows two traveled Come/DC contracts with named own points and adjacent stake/odds, plus an explicit overflow count leading to the full o book. Wide layouts show numbered contract lanes. Synthetic spatial regression tests verify parent odds clicks, independent old/new Come associations, and80×24 visibility. These tests do not convert unobserved travel branches into ordinary capture evidence.

2026-10-13 local policy qualification: held-contract replay loading and keyboard odds edits now share the supported 1× parent cap. Oversized loaded odds and increments fail before edits; odds stay attached to the individual parent and own point. Four synthetic regression tests cover all 24 parent/point combinations, explicit local cent-return oracles, board chips and remove/undo. [Primary review](../../validation/catalog-comparison/craps-odds-policy-primary-review.json) and the exact candidate index bind native checks. They do not close ordinary odds-payout, rounding or AUD-006 late-balance uncertainty. [The newer-build touch follow-up](../../validation/catalog-comparison/craps-touch-placement-followup.md) captures a Pass debit but no roll or settlement; the persistent terminal board remains the documented camera-wake adaptation.

The [independent6bbff499 ordinary successor](../../validation/catalog-comparison/craps-contract-travel.md) now proves two complete fresh rounds: Pass8 establishment, then interactive Pass8Odds plus Come5/DC5 travel with table point8, exact debits, neutral held book, late wallet and ready controls. The source build has its own [ledger](../coverage-6bbff499.json), with no historical closure inheritance. Schema3 requires the odds edit through input and compares the exact settled parent/own-point/principal/odds identities. Compact and wide layouts show eligible `O+6:5`, `O+3:2`, `O+2:3` badges before odds placement, switching to `O●amount` afterward; their mouse targets affect only the named parent. Native Come/DC odds clicks after the final captured state are synthetic continuations. Both layouts animate travel for320ms and preserve own-point labels; compact numeric totals fit within the dice stage. Simultaneous compact flights can briefly cross adjacent odds text, a remaining visual refinement. Source cadence, resolving odds outcomes, working states and AUD-006 stay open.

The [four-round Pass4 odds successor](../../validation/catalog-comparison/craps-odds-resolution.md) now carries establishment, odds input, two neutral turns and integral2:1 point-hit payout through one continuous keyboard replay. Schema4 binds each successive initial book to the prior settlement and refuses skipped inputs or unrecorded policy edits. The winning50c base/50c odds book returns250c/net150c and clears: source LAST WIN250 must never become active250. Compact chip flights now use separate vertical Come/DC columns, leaving fixed names/odds readable throughout320ms at64/80/109columns. These changes resolve the earlier captured-layout overlap; wide lanes retain their geometry. Lay/fractional/seven-out, working/retention controls, larger portfolio motion and exact source cadence remain open.

The [ordinary five-round opposing-odds successor](../../validation/catalog-comparison/craps-dual-odds.md) requires independently placed Come/DC bases, both ownpoint5 odds, held contracts through table5→OFF→9 and neutral11/4, then separate Come225/net125 and DC0/net−100 receipts. The terminal preserves ownpoint5 when tablepoint9 remains after resolution. Optional captured component-return maps now validate each base/odds/point allocation, including the previously unparsed Pass4 components, instead of trusting aggregate gross alone. The final server wallet100025 matches local accounting; the actual final browser UI remains99900. Native atomic credit is an explicit timing adaptation, and complete visible wallet restoration remains an unanswered requirement. No working-control, lay-win or fractional-return parity is claimed.

## Implemented visual corrective successor

The [ordinary mixed standing-book successor](../../validation/catalog-comparison/craps-mixed-wait.md)
adds schema5 replay state for place/lose/hardway wagers separately from line
contracts. Compose `b w4 Enter`, `b w6 Enter`, `b l5 Enter`, `b h8 Enter`,
and `b p Enter`, then roll each recorded round. Exact carried targets and stakes
must match before consuming the next outcome. Wide layout shows all five spatial
chips; compact pagination is an adaptation. Existing reveal/travel/hold effects
supply feedback; no payout or Roll-eligibility policy changes. Four current REA
journeys verify normal/reduced motion at 64×22 and 132×40. Camera and precise
impact/cadence parity remain open.

[The corrective mapping and actual candidate admission](../../../docs/visual-parity-corrections.md) implements the named source/native audit failures for this pack. It records target layout, public reveal/accounting boundaries, actual packaged validation and deliberate adaptations separately from remaining full fidelity and unseen payout branches. No source variant or engine authority is inherited from a sibling pack.

2026-10-13 ordinary mixed total11 follow-up: [source and native mapping](../../validation/catalog-comparison/craps-core-mixed-11.md) binds independent Seven50/Craps50/Field50 debits, fresh5+6, Field gross100 plus two losses, final99950 wallet, emptybook and LASTWIN100 receipt. Keyboard replay and localized chip checks pass64/132 normal/reduced on the unchanged admitted binary. The source winner plate celebrates a100c gross return despite overall-50c net; native foreground emphasis and motion remain open. Compact pagination and a wideField duplicate-final-zero visual defect are explicit. Source Repeat was restored but not operated; local Rebet/Undo checks remain separate. Six newer-build rows close without historical inheritance;28/1325 ordinary verified,1297open.


2026-10-14 [source-bound reveal correction](../../../docs/craps-reveal-correction.md): exact cell centering fixes the Field ghost digit and aligns base/odds hit regions and chip travel. A centered gold settled-return strip preserves final dice and point while negative ticket net stays red outside the central effect area. Pending/new throws and pushes alone never show a win caption. Native geometry/cadence and physical payout collection remain adapted/open. Newer source closure remains28/1325;261tests,145retained+12additionalactualREAprocesses,1221semanticchecks,12colorreadbacks and48kernelTTYcases bind the changed candidate.

## Ordinary working mixed ticket successor

The [captured working-ticket mapping](../../validation/catalog-comparison/craps-working-mixed.md)
is playable through settings `s b b Esc`, then `b w4 Enter`, `b w6 Enter`,
`b l5 Enter`, `b h8 Enter`, `b p Enter` and three separate Space submissions.
Existing schema5, target chips, point9, fractional returns and mixed gross/net
effects preserve all recorded money/book transitions. Four actual REA journeys
qualify compact/wide and normal/reduced presentation. Full source cadence,
camera/impact and compact simultaneous origin visibility remain adapted/open.

## Clock and dice-stage corrective successor

[The REA-source-anchored dice correction](../../../docs/craps-dice-impact.md)
uses elapsed-time cosmetic faces, bounded independent convergence, larger rounded
faces at taller wide sizes and a220ms public outline accent. Compact dice keep
their full faces inside the stage border. Number-lane odds survive shorter
Come/Field/line rows; inline chip flights start at their actual visible rectangles.
Existing accounting and reveal/settlement/restore gates remain unchanged.
284tests/40freshREAjourneys/417checks/59actualSGRreadbacks/48TTY pass; source
coverage remains63/1325. Full camera/physical motion/cadence and all11fidelity
remain open. Shared presentation contains no game-rule or EDGE authority.
