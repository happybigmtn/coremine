# Keyboard and motion translation

This pack uses the shared TerminalGame lifecycle, host selector/session pause, semantic palette, theme mapping, cents formatting, card tiles, shared chip menu grammar and shared popup renderer. Rules, balances, eligibility, deck/card model and settlement remain game-owned. F1 selects games and preserves sessions; F3 selects the shared theme. No global wager or settlement abstraction is introduced.

| Captured/reference requirement | Native equivalent | Evidence/status |
| --- | --- | --- |
| Five hand positions, independent stakes | Five labeled hand columns at wide sizes; focused hand at compact sizes; persistent active book | R1/State/board; layouts are deliberate adaptation |
| Main/PerfectPair/21+3 per hand | `b`, type `m3`/`p3`/`t3` to highlight a seat-specific row, Enter commits selected chip. Prefix `m` first focuses current-seat Main. Arrow/Tab switches seat. | R1; generic keyboard grammar adapted; 14 placement witnesses open |
| Six chip buttons | `i`, mnemonic1..6 highlights, Enter chooses; direct1..6 selects preset while betting. Same shared chip/menu/popup rendering. | Entry native screenshot; original keyboard input |
| Bet placement/debit | Enter on legal target, amount shown on hand/book, balance/active update. Illegal option shows reason. Held Enter and release events cannot create duplicate debit. | R2/accepted center receipt; all other targets local synthetic |
| Deal/commit lock | Space starts round; b becomes a context decision menu after arrival. Opening busy state locks bet changes. | R2 |
| Hit/Stand/Double/Split, insurance | Native direct h/s/d/p/y/n and b mnemonic-highlight/Enter. Separate seat/hand turn focus. | Stand, captured Double, fixed Cash Out and scoped Hit-bust verified separately; Split/safeHit/Hit21 remain open |
| Cash Out offer/acceptance | After captured insurance decline, show supplied$1.63 beside the public dealer. `b`, `c` highlights the shared decision row; Enter accepts once; direct `c` accepts. Credit163c now, remove the hand from active wagers, persist CASH OUT/stake/gross/net receipt | BJ-CO-01..04; exact quote replay; general pricing open |
| Card anticipation/arrival/flip | Anonymous shared tile before public face; sequential opening reveal, localized 220ms gold fade for new faces; 450ms extra-card anticipation; dealer hole/remainder public reveal in ordered steps | R3; visual order/durations deliberately adapted pending detailed frame review |
| Dealer resolution | Dealer up card remains public; hole is anonymous even in rank/suit color/score. 550ms reveal/draw intervals; per-hand result persisted | R2/R3; exact dealer20 loss replay |
| Settlement/balance/restored controls | Readable returned/net/independent result book, 1200ms result hold, then betting restored; reduced motion skips cosmetic timing only | R2; durations terminal design |
| Long/split hand | Public card-label fallback when tiles cannot fit, preserving public card order; compact focus and independent split rows | Synthetic resize/privacy test, adaptation |
| Undo/clear/rebet | u/x/r; refunds/current book validate exact cents; no random fallback for completed replay | Native control discovery open; local adaptation |

Minimum64×22 displays an actionable resize notice below that size; wide mode begins110×36. Hand/book space dominates wager controls. Active consequences, focus and public cards remain legible. Current implementation has no EDGE panel/fake economics. Future player stats/ownership/social/dashboard remain later phases.

Original motion can be skipped using Space/Enter/Esc while busy; ordinary reference autoplay timing is not implied. Skip/reduced mode never lets a hidden card affect publicly displayed score or color and does not bypass rule transitions. Dynamic effects use the host clock and disappear on resize; model state persists.

Native tests distinguish one actual ordinary replay from synthetic split/double/multi-seat/side categories. Root runs the focused Cargo and PTY validation and records the exact tested candidate in validation status. Capture, spec, terminal and engine integration are independently reported.

Cash Out adds a second ordinary replay. The offer/menu expose only JS/QS and AS;8H remains an anonymous tile through acceptance and becomes public at the later dealer gate. Normal motion credits immediately, starts dealer reveal after550ms, and holds the completed result1200ms before controls return. Reduced motion traverses the same semantic states without those cosmetic delays. Exact source-camera duration is unresolved; these are deliberate terminal timings. At64×22, reserve five rows for dealer/actions and seven for the focused hand so the quoted return and card faces remain visible. Wide mode preserves all five hand positions.

The byte-identical schema2 fixture retains its original producer annotation claiming native support was pending. That annotation is historical; the current consumer validates this exact insurance-decline/Cash Out trace. [Public projection](../public-projections.json) names the captured amounts, four packaged process scenarios and the fixture-bound keyboard/rendered test. Local repeat/undo after settlement is verified as terminal behavior only. Lightning Blackjack has no Cash Out action until its own supplied quote and fee/carry contract are captured.

The schema3 Double replay now carries the accepted actual seat3 through the same client journey: `b m4 Enter`, Space, then `b d Enter`. Highlighting and held Enter do not debit; confirmation changes balance99900→99800 and the hand principal100→200 once. The pending face remains anonymous for450ms with a persistent “Double · added$1 · hand$2” consequence; then9C/20 appears before dealer3S and9S/18 at550ms gates. A1200ms result hold follows the once-only400c gross credit. Reduced motion traverses identical rules/cards/money without cosmetic delays. Width64×22 preserves the focused hand and public card labels;132×40 retains all five hand positions.

See `BJ-DB-01..04` for the observed source sequence and unresolved ready-wallet reversion. Native sums the two source payout rows into one stake200/gross400/net200 receipt, retains accounting balance100200 and restores controls. Original Main100c is the local repeat book; later repeat/undo and finite-replay refusal are terminal validation, not additional source control witnesses. Four packaged normal/reduced size scenarios and two named tests bind this projection in [the suite index](../../validation/index.json).

Compact faces now use the shared card-label renderer: fixed three-cell slots and a one-cell gap wrap within the allotted hand region; each rendered card owns a separate TachyonFX region. Public red/white suit colors persist through another card arrival and after expiry, while anonymous slots use neutral color regardless of hidden identity. Resize cancels effects and redraw does not rearm them. The predecessor whole-row pulse and white red suits are retained as failed presentation evidence, not deliberate final design.

2026-10-13 independent16070952 build: [Hit-bust source/native mapping](../../validation/catalog-comparison/blackjack-hit-bust.md) and [evidence](../../validation/catalog-comparison/blackjack-hit-bust-evidence.json) bind one ordinary centre Main100c journey. TD/4H14 against JH has a visible unaccepted46c Cash Out quote; Hit adds no principal and draws KS24/Bust before dealer3H13 is revealed. No dealer draw follows; literal0return and visible99900/active0/REBET reconcile. New coverage-16070952.json has5/267 scoped cases and262open; historical15/266/e3dbcbc6 does not transfer. Schema4 carries the exact quote, actor queue, zero return and finite outcome through native b→h→Enter. BUST appears from public player cards only, before the later hole gate. Card-local cue expiry/resize, wrong wallet/decision rejection, literal rows and duplicate-input protection are tested; final current candidate admission is separately linked below. Capture/spec/full terminal fidelity remain partial; PaperRNG/economics/onchain deferred.

2026-10-13: [ordinary five-seat Split/safeHit mapping](../../validation/catalog-comparison/blackjack-multiseat.md) binds five Main100c reservations, same-dealer six receipts, Split QH/KD→QH9C/KD9S with100c additional principal, safeHit2DAD7H soft20, supplied per-actor quotes and focus. Source LAST WIN1/ready99400 disagrees with receipt99500; native retains99500 and labels the discrepancy. Schema5 complete actor snapshots and shared v/V read-only receipt implement the scoped behavior. Current199named tests/strictClippy/build pass; current100packagedprocess/774rendered/48PTY/themechecks and8actualSGRreadbacks pass; exactcandidate in suite index. Current-build29/268 scoped rows/239open, one prior reconciled journey; original15/266 remains separate. Fullfidelity and later stages remain open.

2026-10-13: [ordinary five-seat natural/push mapping](../../validation/catalog-comparison/blackjack-natural-push.md) binds the retainedv2 normal source round to a new native fixture. FiveMain100c, naturalTD/AS auto-skipped, ownedStand actors0/1/3/4, shareddealerJC/TH20, literalnatural250/push100/loss0 yield350gross/−150net/99850; receipt/transport/visible earlyrestoredcontrols agree. Driverexit1 and staleactor annotations remain failures; nextsource action/later stability open. Native publicbadge/finitecue/compactspotlight and actor-safe inspection are explicittranslations.202tests/104actualprocesses/828renderedchecks/48PTY/12actualSGRreadbacks pass. Currentbuild33/270scoped cases/237open, two scopedreconciledordinary sequences; separateSplitwallet discrepancy and all11fullfidelity/later stages remainopen. Original15/266 isindependent; PaperRNGunchanged.

2026-10-14 focused delivery: a permanent five-seat overview now survives compact inspection.
At 64×22 it shows each hand position and public total (split totals remain separate); larger
screens add exact stake and BET/DEAL/PLAY/WAIT/DONE/BJ/RESULT labels. Current-seat inspection
is underlined, while the actionable actor uses `›`. Opening focus follows each newly public
face; concealed cards contribute neither score nor result labels. Split arrivals use two
450ms gates, preserving the first public face while the second remains anonymous. Busy
panels show “Space skip · locked” and withhold the next actor's action heading until arrival
finishes. Direct `h` remains Hit during a decision; h/j/k/l navigate while betting and the
shared popup retains mnemonic → Enter confirmation. All source payouts remain unchanged.

The [delivery index](../validation/parallel-20261014-overview.json) records 27 focused tests,
strict focused Clippy, and one actual REA6.5 normal five-seat packaged journey with22 checks.
This batch adds presentation coverage without changing the ordinary-source coverage roster.
The overview and precise split cadence are terminal adaptations; source wallet disagreements,
whole-game fidelity and later engine/economics stages remain open.

2026-10-14 bounded split disclosure increment, awaiting root validation: split rows
now explicitly name H1.1/H1.2, preserve each hand's state-supplied stake and public
total, and render only publicly disclosed split cards. The accepted pair separates
into two persistent rows before replacements appear. Source16070952 ordinary v3
frames00247 (1791923600.974547),00250 (1791923601.438048),00252
(1791923601.783370) show the separated Q♥/K♦, first9♣, then second9♠ respectively.
These frames support sequence/endpoints; variable sampling does not establish
precise trajectories or timing. Native keeps its existing450ms replacement gates.
Unarrived replacement backs are no longer painted merely because the replay model
already stores future cards. The dealer's separately observed hole back is unchanged.

Hand identities/stakes/totals remain above the felt; action arrows and highlighted
split tiles require the existing ready state and table.turn. Narrow wide-layout
split labels stack the public total below identity/stake when needed, retaining
soft/BUST text. Compact split rows keep card labels. Invisible cue anchors refer
only to the already accepted Split and public row geometry; they paint no payload,
read no future identity/count and retain the existing localized face cue. Resize
continues to cancel effects while public state and hand identities persist.

The scoped source/native self-review, reviewed actual RGB frame paths, disclosure
mapping and pending checks are retained in
`research/evidence/blackjack/tmux-20261014-fidelity/comparison-and-plan.md` and
`evidence-index.json`. The predecessor captured executable is e78ac8a184fdb22e;
its imagery does not validate this changed source. Focused public-buffer, sequential
replacement, keyboard-lock, resize, normal/reduced/skip accounting and synthetic
mixed-book tests await coordinator Cargo admission. Opening/non-split cards, dealer
sequence, all enabled wagers and accounting are unchanged. Source horizontal card
travel, back-in-flight/turn, audio/camera, exact timing and new-candidate full size/
motion/resize comparison remain open. The995→994 source ready-wallet contradiction
continues to be labeled; no pricing, payout or readiness rule is inferred from motion.

2026-10-14 retained-data financial reconciliation: the ordinary five-seat
Split/safeHit round reconciles to99500c. Initial100000c minus five Main100c bets,
minus the additional Split100c, plus the literal Push100c equals99500c. The latest
same-wallet transport update (version5, network event85) also reports99500c.
There is one paid PlaceBets request; the next-game identifier does not establish
another paid round. Keep native99500c and the captured receipt amounts. The later
restored frontend display99400c remains an unexplained visual divergence; neither
an extra100c debit nor withheld Push credit is justified. The independent audit
and fresh coordinator assertions are bound in
[wallet reconciliation](../../validation/catalog-comparison/blackjack-wallet-reconciliation.json).
This closes the financial arithmetic question for this retained journey only;
frontend cause, restored-display parity, new-candidate native validation and all
unobserved wager/outcome coverage remain open. No pricing or engine change follows.
