# Baccarat terminal translation

The same binary routes to the typed Baccarat pack in `src/baccarat`; shared shell, context menus, chip presets, money formatting, panels and palette live outside game rules. Local shoe randomness and settlement are explicitly an offline reference. Production economics and chain integration are deferred until all eleven reference packs are complete.

The [source-matched slot correction](../../../docs/baccarat-card-position.md) now
places Player's third card left and Banker's right, reserving slots before deal.
Normal/reduced compact/wide actual SGR reads and a hidden-hand privacy comparison
verify geometry without changing reveal or accounting order. The same increment
qualifies the separate ordinary G Banker placement; its mixed continuation failed
before submission and does not establish a new payout.

| Browser interaction/state | Native equivalent | Implementation and verification | Remaining limitation |
| --- | --- | --- | --- |
| Join a Commission shoe A–F; separate No Commission G–L | `t`, table letter, Enter; `c` switches the six-shoe group | Twelve independent local shoes; shared Baccarat balance; session-book test | Browser simultaneous dealing/join/leave transitions not yet reproduced |
| Select a chip and place Player | `i`, preset, Enter; `b`, `p`, Enter | Literal shared chip/menu components; v4 fixture journey matches debit | Below-minimum amounts remain visibly marked preview; an all-invalid book cannot start a paid hand |
| Contextual side targets and constraints | `pp`, `bp`, `pf`, `ep`, `pb`, `bb`, `s6` inside bet menu | Typed bets, configured labels, disabled reasons and revalidation | Positive allowance is quoted before Enter; fresh half-cap mixed settlement is captured; aged filtering/refund settlement remains open |
| Wager increment, undo, clear, double, repeat | Enter, Backspace, `u`, `x`, `d`, `r` | Shared balance; partial main-first Double; pre-filter Repeat; effective-cent undo | Dependent-main removal, undoable Clear and preserved per-table drafts remain deliberate native adaptations |
| DEAL submits one immutable outcome | Space starts a deal; betting locks | Pure submission projection; refund removed/trimmed reservations once, freeze submitted book, then obtain cards | Local normal outcomes use a seeded offline shoe |
| Face-down deal, card flip and total progression | Card-back glyphs, staggered textual cards, totals from visible faces | TachyonFX sweep/foreground pulses; P1/B1/P2/B2 deal then P1/P2/B1/B2 flip | Cosmetic native duration 2.8 seconds intentionally shorter; browser has 3D camera and collection motion |
| Banker natural wins; Player loses; controls restore | Visible totals, natural label, gross/net and balance; betting resumes | Captured Player loss is compared through real native keys and state | Preceding seven historical hands are unknown and are not invented |
| Skip/reduced motion | Space/Enter while resolving skips cosmetic animation | Same selected outcome, exactly one settlement; seeded comparison test | Browser skip availability needs independent capture |
| Road panels | Compact chronological P/B/T strip; `o` changes label/view intent | Current local outcomes and colors remain readable | True Big Road/Bead geometry, derived roads and predictions are omitted; labels explicitly say compact chronology |
| Free hands | `f` deals one stake-free local hand | No wager creation; normal draw path | Browser batch/all-table free hands and face-down-only treatment omitted |
| Help/settings/navigation | `?` keyboard and evidence help; F1 shared game selector | Shared modal grammar and paused session switching | Browser sound/history/settings content not fully reconstructed |
| Resize/accessibility | At least 64×22; selected-wager list scrolls in small layouts; no-motion option | Five terminal sizes render; all ten targets keyboard reachable | Packaged PTY validation is indexed by the root verifier separately |

`App::capture_replay` validates the sanitized witness and labels its instructions CAPTURE REPLAY. It requires the original stake/configuration and refuses a second recorded deal. Ordinary local play remains separate. Captured observations, help-derived rules and synthetic cases are distinct in the independent ledger.

This pack is playable and captured ordinary losses are carried through implementation and verification. The separate [No Commission G slice](../../../docs/baccarat-no-commission.md) preserves its own configuration, supplied policy, five-card Player loss, Repeat and Undo. Full Baccarat parity still requires aged below-minimum filtering/refund settlement, selected-shoe/free-batch coordination, real roads, manual shuffle/cut, history/settings/recovery, No Commission Banker/Super6 payouts and rare side outcomes. Full suite completion cannot be inferred from implemented menu entries or passing synthetic tests.

## Per-wager completed results increment

`v` now opens the shared read-only receipt; arrows/Home/End inspect individual wagers and Esc/v closes. Wide layouts separate live NEXT BOOK and LAST COMPLETED; compact layouts retain Last Rn and per-target result summaries. Exact principal, upfront fee, gross return, signed net and saved round/balance are projected from this pack's existing settlement authority. Returns/half returns take precedence over win/loss; matched multipliers on losing wagers are informational. New bets, table changes and shuffle do not relabel an old completion; successful free hands publish an explicit no-wagers receipt. Transaction inputs inside the view cannot mutate the book.

[The bounded implementation mapping](../../validation/catalog-comparison/settlement-display-plan.md), [independent financial oracle/review](../../validation/catalog-comparison/settlement-display-review.md), [actual native keyboard/layout review](../../validation/catalog-comparison/settlement-display-visual-review.md), and [exact candidate index](../../validation/index.json) bind this change. Ordinary browser fixture provenance is preserved; synthetic tie/cap/width/lifecycle checks remain synthetic. Source outcome coverage and full animation timing parity remain open. Economics and engine adaptation remain deferred.

## Supplied policy, preview and submitted wager increment

The source-derived policy implementation follows [the actual game/shared-script review](../../validation/catalog-comparison/baccarat-submission-implementation-plan.md). Each shoe has explicit limits and rational coefficients. Generated local shoes start with the captured fresh policy; no312-card heuristic manufactures provider updates. Actual `nextBetLimits`/`nextCoefficientReductions`, low-risk restrictions and optional table caps still need independent execution/configuration coverage. Lightning and Golden Wealth retain their own policies.

`Table::quote` exposes requested/effective cents, total reservation and warnings. The shared bet popup puts a clipped increment before the payout ratio so it fits at64×22; confirmation debits only that increment. Below-minimum reservations are labeled preview. `submission_projection` is pure and runs mains before sides. `submit` commits a nonempty projection and refunds rejected principal once before consuming cards. A persistent third status line shows preview→submitted, refund and first two affected targets during the deal/result. Refunds are excluded from paid receipt principal/gross/net. The complete typed change list remains available internally; longer target lists abbreviate with a count.

Repeat restores `last_preview`, saved before filtering; `last_stakes` and paid receipt rows describe the submitted book. A free hand publishes a zero-wager completion while preserving the prior paid repeat book. Double checks the full potential increment budget, then applies main-first per-target acceptance/clipping with one undo. Held financial shortcut repeats do not mutate money. Essential repeat/double hints stay above the host footer; other controls remain on the spare status line when there is no submission summary.

Deliberate adaptations/open branches: sub-cent positive room is a zero-debit/error rather than reference zero-chip history/sound; Clear remains undoable; dependent-main removal is guarded; per-table drafts and global undo history differ from the reference selected-book lifecycle; an empty submitted projection retains the preview and blocks paid Deal. Equal-priority insertion order, dynamic configuration updates, optional whole-table/low-risk rules and full ordinary control parity remain open. Negative cap reduction follows the captured one-pass trim, including truncating the rejected amount toward zero and not inventing a second minimum sweep.

22 focused Baccarat tests include literal source/synthetic policy oracles, public card/privacy stages, once-only refunds/receipts, free-repeat continuity and compact pre-confirmation quotes. New normal/reduced packaged scenarios are explicitly **synthetic supplied-policy journeys**, not additional Evolution ordinary captures. The historical original Player fixture remains byte-identical. Exact candidate validation is owned by [the root index](../../validation/index.json); the [new bounded browser attempt](../../validation/catalog-comparison/baccarat-submission-v2.md) closes no cases.

## Captured mixed book and Player third card

[The ordinary half-cap contract](../../validation/catalog-comparison/baccarat-ordinary-cap.md) now has a second explicit replay projection. Schema2 validates each placement's requested/effective cents, cumulative debit, supplied shoe policy, immutable submitted book, per-wager gross/net, final wallet, fresh round and exact five-card count. `b p Enter` reserves100c; `b pf` previews50c from a100c chip; Enter reserves50c; Space requires the whole recorded book on Commission A. Policy or book changes cannot silently reuse the recorded hand.

Normal presentation shows backs, then the four initial faces, then Player J♦ and the Banker result. The shoe count remains357 until settlement and then becomes352 exactly once; receipt rows show Player−100c and PerfectPair−50c at round10/balance99850c. A compact/wide, normal/reduced regression checks the journey, selected per-wager receipt, read-only input guards and exhaustion of the one recorded hand. The historical schema1 file remains byte-identical. Repeat/Undo after this new fixture are native-only continuation, because this ordinary campaign did not click them. The compressed native reveal is an explicit adaptation; source 3D motion/timing and collection remain partial.

## Ordinary mixed Player/Banker win and focused impact cues

[Literal source evidence](../validation/ordinary-mixed-banker.json) and `research/evidence/parallel-baccarat-v1/verify.py --verify-only` bind the unchanged **52e67a61 Commission A** build independently of the earlier half-cap hand. Scene-reviewed $1 Player and $1 Banker placements each debit100c. The owned fresh request submits exactly those two wagers; the correlated result deals Player J♠ Q♣ 4♥ versus Banker6♥ 10♣, totals4/6, round51→52 and cards161→156. Literal per-wager returns are Player0c and Banker195c. The same-account wallet moves100000→99800→99995c; completed gross195c/net−5c is distinct from the announced195c winning return.

The ordinary recording retains1,758 normal timestamped frames and the actual game iframe/CDNs. Source frame01346 shows BANKER/YOU WIN1.95, the losing Player chip collected, and Banker stake1 plus profit0.95 while the wallet remains998. Frame01407 shows the cleared board, wallet999.95 and returning blue REBET. The final DOM/screenshot independently corroborates restored controls. The original collector incorrectly waited for footer0 after the source changed to LAST WIN1.95; this failure is preserved and is not relabeled as an automatically successful scenario. Attempt2 stayed loading and contains no wager. Neither attempt clicked REBET, Undo or Double.

| Captured behavior | Native equivalent | Verification and unresolved work |
| --- | --- | --- |
| Player/Banker chips inhabit their own targets | Gold stake amounts remain beside each target; accepted increments pulse only that target | Shared `process_wager_cues`, keyed by table+bet and current scene geometry; 250ms finite cue. Failed placements never cue; remove/undo/clear/resize cancel. Literal browser chip stacks/travel remain a visual adaptation. |
| Individual black/red card faces arrive before the result | Anonymous backs use neutral color; public faces use suit color and existing220ms local arrival pulse | Hidden rank/suit/winner cannot influence anonymous card colors. Full source3D motion and wall-clock timing remain open. |
| Banker result and195c win appear while credit is pending | Local winner header receives one500ms WHITE→GOLD cue; after all five public faces, rows show Player LOSS0 and Banker WIN1.95 pending, with aggregate net−0.05 | `App::public_pending_returns` projects only public cards plus the immutable submitted book. No wallet change, completed receipt or shoe advance until settlement. |
| Payout collection finishes and betting restores | Once-only credit999.95, round52, shoe156; read-only per-wager receipt and resumed keyboard wagers | Source monetary amounts and replay stages are exact. Native2.8s presentation is deliberately compressed. Existing `r`/Undo continuation is synthetic here; Space still means native DEAL. Source contextual REBET/DEAL orchestration needs its own ordinary input capture. |
| Source winner return differs from total mixed-book performance | Completed Player−1.00 / Banker+0.95, aggregate−0.05 | Every wager keeps its own literal row; an aggregate-neutral reassignment of returns is rejected by fixture validation. |

`ordinary-player-banker-banker-six-52e67a61.json` adds an explicit schema2 replay. Historical fixtures/scenarios and closure lists remain unchanged. Four prepared tests cover normal/reduced64×22 and132×40, hidden/public/credited boundaries, input locks, finite replay, per-wager forgery, target-local cues/cancellation and the real `CasinoApp` footer. Focused compilation, real packaged REA journeys, colored terminal readback and exact committed admission belong to the root validation gate and are **pending**, not inferred from prepared tests. No new source case is marked closed by this handoff.

## Implemented visual corrective successor

[The corrective mapping and actual candidate admission](../../../docs/visual-parity-corrections.md) implements the named source/native audit failures for this pack. It records target layout, public reveal/accounting boundaries, actual packaged validation and deliberate adaptations separately from remaining full fidelity and unseen payout branches. No source variant or engine authority is inherited from a sibling pack.

## Ordinary G four-target replay

[The four-target mapping](../../../docs/baccarat-four-target.md) binds the source
Banker25/Player1/Tie1/Super6 1 book to the unchanged replay implementation. Native
keyboard placement shows four target-local chips; four public natural cards
precede the2gross/−26net credit, exact974 completion and individual `v` receipts.
`r`/`u` match actual source full-book946/974 continuation; a second captured deal
is refused. Compact/wide normal/reduced packaged journeys and actual colored
cells pass. Native explicitly selects1 via `i 2 Enter`; source denomination
uncertainty is not silently reproduced. [Public chip collection](../../../docs/baccarat-chip-collection.md)
now removes losing badges before credit and shows separate stake/profit chips
on winning targets. Native220/180ms motion is an explicit timing adaptation;
the reserved book and wallet persist until settlement. True roads, source3D camera/cadence and the preceding
four unknown historical hands remain omitted. Capture/spec/native/engine states
are separately recorded; full Baccarat and eleven-game fidelity remain open.


## Ordinary G all-ten-target hand

[The evidence-to-implementation mapping](../../../docs/baccarat-ten-targets.md)
binds all ten enabled placements and receipts, a correlated fresh0→1hand,
Player9♣K♥ versus Banker6♥2♣, literalPlayer2/PlayerBonus2 and eightzero returns.
Wallet1000→966→970 and actual fullRepeat936/Undo970 are independently witnessed.
Schema3 preserves literalshoe0→401;416deck/11burn are explicitly static inference,
not observed burn rank. Native verifies tenboardchips and separate Player/main
and PlayerBonus principal/profit clusters before credit, allten selected read-only
receipts, immutable pending money and exhausted-replay refusal.345guards/295tests,
36freshREAjourneys/243completed-drawchecks/20SGR/48freshTTY bind the exactcandidate.
G52/214source rows verified,162open; otherbuilds/configurations remain independent.
Current Perfect/EitherPair centrepanel and vertical side rows differ from source
upper/middle/lower targetgrid: fullspatialparity remains required. Exactsource
camera/cadence, denominationselection, burn/shuffle/roads, opposite side outcomes,
Banker6/Super6wins, tiepush and H-L stay open. Engine/economics/onchain deferred.


## Source-observed three-level betting grid

[The current grid mapping](../../../docs/baccarat-bet-grid.md) supersedes the native
shared-pair/vertical-side layout described in earlier candidate evidence. Upper:
PerfectPair/PlayerBonus/BankerBonus/EitherPair. Middle:PlayerPair/Super6/BankerPair.
Lower:Player/Tie/Banker. Cards stay above; every wager has a stable named chipcell.
PlayerBonus and Player winnings stay in their separate upper/lower cells before
credit. Compact book preserves exact selected stake, public receipt and any
submission/refund change; allchip choices and required navigation/edit controls
remain visible. NoCommission Banker emptycell shows1:1; exception remains in
contextual policy/help. Sourceperspective/camera/cadence and unseenbranches remain
open.347inputs/297tests/36freshREA243checks/20SGR/48TTY plus four same-contract
version comparisons qualify finite translation. G52/214unchanged; no newsource
round/closure or later-stage authority is inferred.


## Ordinary natural-hand timing follow-up

[The timing mapping](../../../docs/baccarat-cadence.md) and
[requirements](../validation/cadence-obligations.json) supersede the earlier
compressed native deal. Player faces turn at 6.25/7.45 seconds, Banker faces at
8.55/9.80 seconds, and natural-hand controls restore at 14.30 seconds. Those
boundaries lie within reviewed ordinary G sample intervals. Four back arrivals
approximate the observed deal interval; 3D flight and third-card timing remain
terminal adaptations. Skip/reduced motion preserves one receipt and one credit.
Source wallet credit precedes reset; the native combined credit/control boundary
remains an explicit open requirement. Camera, clearing paths, preparation/burn,
audio and unseen payout branches remain open. G coverage stays 52/214 verified,
162 open; no new source round/case. Qualification: 349 inputs, 299 tests,
36 fresh REA journeys/263 completed-draw checks, 40 SGR/40 PNG and 48 TTY cases,
plus two predecessor comparisons/ten named money checks. Later stages deferred.

## Five-card collection and credit increment, 2026-10-14

The retained ordinary Commission A round51→52 (52e67a61, Player J♠ Q♣ 4♥,
Banker6♥10♣, mixed100c/100c book, gross195c) separates displayed wallet credit,
card/chip collection and restored controls. Corrected after independent actual
image review: source01367 still shows wallet998;01368 first shows999.95 in the
inspected adjacent pair, while winning chips and stationary cards remain.
The visual credit CDP interval is(1791940945.515594,1791940945.561929];
1372 shows card collection;
1389 has no winning chips;1412 shows blue REBET, corroborated by the final
enabled-control DOM. Network balance receipts arrive earlier and are a separate
clock. The private reviewed storyboard is
`research/evidence/baccarat/tmux-20261014-fidelity/review.md` and its digest index.
That predecessor's1366→1367 credit claim is rejected; preserve it as historical
evidence. The correction and exact image hashes are in
`research/evidence/orchestration/catalog-visual-candidate-v4/reviews/baccarat-independent/review.json`.

Five-card native playback retains the existing adapted face boundary11500ms,
credits once at13500ms while locked, collects already-public faces toward a left
discard footprint at13700–15000ms, clears receipt-derived chip clusters14600ms,
then restores wagering16000ms. These absolute timings, simultaneous gathering,
original portrait cards, missing camera/audio and persistent final totals are
terminal adaptations. Motion completion cannot credit money. Resize reprojects
current anchors without restarting the cue; skip/reduced motion settles once.
Public totals, Bonus/return previews and third-card presence keep their existing
disclosure gates. The ten-target topology and enabled mixed wagers remain.

The archived visual-v4 executable passed the common387-test/Clippy/build checkpoint
and an actual132×40 normal REA journey: mixed debit, pending result, credited/locked,
visible collection, cleared/busy, readiness, rebet and undo. Independent actual
color review confirms that bounded ordering and money; the discard destination
is visually unclear and busy key hints still advertise unavailable actions.
Normal/reduced64×22/132×40/critical-resize acceptance remains incomplete.
This closes no source coverage row. Natural
credit/reset remains combined; six-card timing and reset remain adaptations/open.
Other five-card outcomes exercise this presentation without inheriting ordinary
Commission A payout or timing verification. Full chip-to-rail travel, camera,
all-wager payout parity and canonical engine integration remain open.
