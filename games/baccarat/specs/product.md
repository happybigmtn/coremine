# Baccarat reference behavior and evidence

This pack is a playable, partial reconstruction of the exact standard First Person Baccarat demo. It does not establish parity for Lightning Baccarat or Golden Wealth Baccarat, and it has no payment authority. [The independent ledger](../coverage.json) contains 382 obligations; [the capture index](../observations.json) preserves failures as well as usable witnesses.

The independent [2a68c59a G ledger](../coverage-2a68c59a-no-commission.json) has
34/214 source cases verified. The original Player-loss/Repeat/Undo and separate
Banker placement now have an additional [ordinary four-wager hand](../../../docs/baccarat-four-target.md):
Player1 returns2, Banker25/Tie1/Super6 1 return0, fresh round4→5,
wallet1000→972→974 and actual full Repeat946/Undo974. WinningBanker6/Super6,
other side outcomes and H–L remain open. Original-build closure does not transfer;
source denomination behavior and collection/cadence remain unresolved.

The installed REA 6.2 schemas were checked separately from the pinned 6.4 source documentation. REA inspected and photographed the launcher page; its parent-frame inspection is not a complete game-frame export. The companion browser driver retained actual responses for `rngbaccara.regular.f73e7557.js` (848,899 bytes, SHA-256 `61bd704692d9676293532420b9bef9dfd7f826cbade8317ff7614475f8fc9f59`), shared dependencies and the in-game help bundle. Exact source provenance is in [manifest.json](../manifest.json). For this earlierf73 artifact, whole-bundle semantic analysis and server internals remain unperformed; the newer2a68c59a G analysis is independently partial.

Ordinary play stays inside the official iframe, uses an isolated owned browser on port 9229, allows normal service workers, and requests normal motion. No response replacement or precise V8 coverage was attached. Companion canvas coordinates derive from the current visible canvas bounds and the named close-table scene. Every intended debit has an explicit total predicate; this predicate does not by itself establish target identity. The reliable round also confirms the submitted `PlayGame` wager identity.

## Captured ordinary journey

`research/evidence/baccarat/ordinary-player-v4` is the complete named witness. The initial Commission shoe A has seven prior hands. The user joins it, selects $1, and puts a chip on Player. Balance decreases from $1,000 to $999 and active stakes become $1. Submitted `PlayGame` contains Player $1. The fresh result is Player 4♥ + 8♥ = 2 against Banker 3♠ + 6♦ = 9, a Banker natural. Player loses: gross return $0, net −$1, balance $999, active stake $0, shoe round count eight. The driver waits for the reused spin control to say REBET, actually clicks it, confirms a new $1 debit to $998, and clicks Undo to restore $999 and zero active stakes. The sanitized [fixture](../fixtures/player-loss-natural-nine.json) binds this sequence to native keyboard input.

The baseline retains 341 timestamped frames over 21.908 seconds, including loading, joining, placing, dealing, flipping, the Banker result banner, card collection, restored controls, repeat and undo. Reviewed frames 212 and 224 show face-down alternating dealing; frame 235 shows Player's first face while the remaining cards are backs; frame 250 shows both Player faces and Banker's first face; frame 280 shows both totals and the Banker banner; frame 300 shows collection. These are sampled checkpoints, not exact event boundaries or a fixed frame-rate claim.

Other preserved captures have narrower claims. `ordinary-player-v1` receives Banker 4 against Player 3 and debits $1, but its mistaken repeat-selector deadline prevents a complete terminal-control binding. `ordinary-player-v2` receives a six–six tie and restores the Player stake to a $1,000 balance; the final state records REBET and LAST WIN $1, but its obsolete total-bet predicate fails. `ordinary-player-v3` encounters CUT THE DECK on an empty shoe and cannot place the intended chip. Those failures remain separate from v4 completion.

## Discovered rules and configurations

The Commission group contains shoes A–F; No Commission contains independent shoes G–L. This is observed in ordinary `GameSetup`, not a claim that every shoe was played. Nine targets appear on the Commission table: Player, Banker, Tie, Player Pair, Banker Pair, Perfect Pair, Either Pair, Player Bonus and Banker Bonus. No Commission adds Super 6 according to the actual setup and exposed help. [configuration.json](../fixtures/configuration.json) keeps the exact limits and coefficients without session identifiers. The separate [2a68c59a G witness](../../../docs/baccarat-no-commission.md) now binds an ordinary Player loss, Repeat and Undo. WinningBanker/Super6 payouts and H–L journeys remain open; the separate four-wager G hand witnesses losses and Playerwin without inherited closure.

Captured help describes eight 52-card decks, face values modulo ten, naturals stopping both hands, and the Player/Banker third-card matrix. Player pays 1:1, commission Banker 0.95:1, Tie 8:1, and either rank-pair target 11:1. Perfect Pair matches rank and suit in the first two cards: one matching hand pays 25:1, both 200:1. Either Pair pays 5:1 for a rank pair in either hand. A main Player or Banker wager pushes on a tie. No Commission Banker pays 1:1 except a winning six pays 0.5:1; Super 6 pays 15:1 on a Banker win totaling six. Bonus payouts are 1:1 for a natural win, push for a natural tie, and 30/10/6/4/2/1 for a non-natural winning margin of 9/8/7/6/5/4. These claims are help/configuration evidence; synthetic tests verify our translation, not every ordinary payout branch.

Initial main limits are $1–$10,000; Tie, Player Pair, Banker Pair and Either Pair $1–$2,500; Perfect Pair $0.50–$100; Bonus $0.50–$500; Super 6 $0.50–$250. Perfect Pair, Bonus and Super 6 require combined main wagers and may not exceed half of them. Separate aged and fresh setup messages expose different side limits and coefficients. The exact tightening threshold and dynamic transition remain unverified; no 312-card transition is inferred. Ordinary aged-shoe `ordinary-roster-mixed-v1` actually exposes reduced pair limits $625, Perfect Pair $25, Either Pair $1,250 and Bonus $250, with the 20% main-wager condition. It also accepts a capped $0.60 side increment after $3 in mains, contradicting a naive all-or-nothing $1 minimum model. That campaign stopped on the per-bet expected-total mismatch, before settlement. The native client now carries the source-derived clipped-preview/submission distinction through typed policy and keyboard controls; the fresh half-cap submission and mixed loss now have an ordinary witness described below. Aged below-minimum filtering/refund settlement remains unresolved and no nine-target mixed closure is claimed.

The exposed journeys include join/leave, free hands for one/all shoes, commission switching, road selection and sorting, shuffle, shuffle skip, cutting the deck, scorecard predictions, help, sound, settings and history. Capturing a control's existence does not verify its outcome. Derived roads, true road geometry, simultaneous multi-table dealing, manual cut, recovery and jurisdiction-specific availability remain open.

## Preview/submission requirements and evidence boundary

| Requirement | Evidence / native verification | Remaining question |
| --- | --- | --- |
| BAC-PV01: show requested and effective increments before/after confirmation; reserve effective cents once | Captured aged60c preview plus actual61bd/vendor6de9 code; fresh b186 $1 requested/$0.50 accepted Perfect Pair submission and settlement; keyboard quote/undo and compact-menu tests | Exact intended aged target and ordinary submitted amount were not witnessed |
| BAC-PV02: revalidate pending book before cards; remove/refund below-minimum reservations; receipt only submitted principal | Actual `currentValidBets`/`processBetsToSend`; pure projection and literal300c mains/60c Pair tests | Actual filtering/refund-to-settlement journey still absent |
| BAC-PV03: preserve pre-filter Repeat identity; free hands do not erase paid repeat | Paid CH stores raw preview; repeat/free path source review; typed free→repeat regression | Ordinary mixed/free/repeat execution and table-switch lifecycle open |
| BAC-PV04: main-first partial Double with full potential-budget gate and one undo | Actual processor/order; literal300→450 book and wallet tests | Ordinary capped Double and equal-priority insertion-order branches open |
| BAC-PV05: use supplied per-shoe limits/coefficient maps and separate variants | Independent fresh/aged GameSetup maps, new A42 configuration; no inferred312-card transition in native code | Dynamic next maps/shuffle/cut updates, optional table/low-risk rules, No Commission ordinary coverage open |

The new normal-motion [Baccarat v2 attempt](../../validation/catalog-comparison/baccarat-submission-v2.md) independently retains actual iframe/CDN/configuration and1,895 timestamped frames, but no accepted wager, `PlayGame`, result or settlement. Fresh source comparison corroborates the reviewed policy structure only. Native policy tests/process journeys are synthetic/source-derived; tutorial discovery, ordinary capture, terminal validation and engine/economics authority remain separate.

## Ordinary fresh half-cap mixed settlement

[The new capture contract](../../validation/catalog-comparison/baccarat-ordinary-cap.md) binds Commission A round9→10, 357→352 cards, $1 Player plus a nominal $1 Perfect Pair click clipped to $0.50. Actual PlayGame submits both effective amounts. Player 7♣+5♣+J♦ totals2; Banker 9♦+7♠ totals6 and wins. Both wagers return zero; balance stays $998.50 after the $1.50 debit and active stakes clear. Final frame278 and final DOM show fully visible enabled REBET. The earlier restoration snapshot catches the footer still entering and is not the sole visible-controls evidence.

This independently closes five named placement/mixed/loss/third-card rows on build52e67a61. It does not prove below-minimum submission refunds, aged limits, minimum rejection, optional table caps, No Commission, ordinary Repeat/Undo or all-target mixing. Source/server payouts for unplaced winning spots do not count as wager payout witnesses. The new schema-2 native replay carries requested/effective increments, both receipts, ordered third-card reveal, once-only settlement and observed shoe counts. Native Repeat/Undo after that replay remain synthetic continuation.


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
