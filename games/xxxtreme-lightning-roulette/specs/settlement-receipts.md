# Public lightning feedback and completed receipts

Observation modes: retained **normal-demo** receipts and frames; new
**terminal-design** behavior and **synthetic native stress fixtures**. This batch
adds no ordinary source target or settlement witnesses. The unchanged ordinary
37-straight fixture remains the financial authority for its single recorded
round: number 1, 100 + 500 = 600×, stake 10c, returned 6000c, book net 5630c,
balance 105630c. Its capture and visual timing limitations remain in
[SPEC.md](../SPEC.md).

The retained motion contact sheet shows original target chips, lightning panels,
wheel motion, the public winning number and the $60 winning return. These justify
preserving those public identities in the terminal. Their sparse sampling does
not establish the exact 100-to-600 transition cadence. Native phase timing is an
explicit compressed adaptation.

## Completed financial feedback

After settlement, each played target retains one local badge: a green ● for its
returned amount or a muted − for its lost stake. A split or corner uses its own
boundary anchor. Number badges stay in their own cells, independently of public
lightning quotes. Compact layouts use markers, with exact amounts in the receipt.
A roomy amount that exceeds its cell width also uses a marker, avoiding a clipped
amount. The next active book replaces these markers with current stakes.

**v** opens the active book while stakes exist, and the completed receipt on an
empty board. **V** opens the preceding completed receipt even after new wagers
are placed. The receipt preserves its own completion sequence and balance after
credit. It lists every wager's stake, fee (zero for this variant), returned amount,
net and win/loss; the selected winning lightning straight includes its matched
return multiplier. Other wager types retain ordinary settlement. Receipt arrows
and hjkl navigate details. Enter, Space, rebet and clear are consumed without any
wager or accounting action. Esc or v closes the view.

Settlement, skipped motion and reduced motion use the same completion boundary;
opening a view never settles or credits again. Replay also checks the captured
post-placement wallet before disclosing the recorded round, matching its existing
exact-book requirement.

## Readable and ordered lightning

At 64×22, the two-line wheel interior now shows an already public chain's endpoints
through its chain phase, then the latest already public additive double-strike
components through its double phase. The wheel arc returns for wheel motion.
The public lightning strip retains number-to-multiplier identities below the
board. Hidden endpoints, second components and winning numbers are never used by
these projections. Roomy layouts retain the separate chain and double lines.

Normal fixture timing remains 600ms yellow, 1500ms chain, 2400ms double,
2900ms wheel, 3300ms winning number, 3800ms settlement and 4600ms readiness. If a
synthetic or later captured sequence has more events than one fixed slot can
show, subsequent phases extend so all yellow, chain and double reveals occur
before the number, settlement and restored controls. Event spacing is 180ms.
This is a native ordering guarantee, not a recovered source timing model.

## Checks and open work

The focused tests in [xxxtreme_lightning_roulette.rs](../../../tests/xxxtreme_lightning_roulette.rs)
cover the ordinary 37-target receipt in normal/reduced motion and 64×22/132×40,
read-only navigation and controls, preserved receipt balance after rebet,
compact chain/double gates, a synthetic ten-double sequence without early result
or credit, and replay wallet mismatch rejection. The seven independent grid
checks remain required for centre/edge/corner navigation and target-local chips.

The coordinator binds packaged process captures and shared admission to their
exact executable/source identities. This batch does not close ordinary mixed
inside/outside settlement, chain-winning receipts, every double combination,
caps, enabled nonstraight targets, racetrack/saved bets, speed modes, recovery,
full source/visual parity, or PaperRNG integration.

[The scoped evidence index](../validation/settlement-20261014.json) records the
REA 6.5.0 process results, exact executable digest, current source/fixture hashes,
retained earlier candidate and companion PTY renders. Both finite journeys pass:
64×22 normal motion and 132×40 reduced motion, with reciprocal resizing and
identical recorded settlement. This does not establish new browser behavior.

Actual PTY review found that the shared shell's last-row shortcut panel clips the
long compact game footer, hiding the v/V labels. The receipt actions work and are
explained in help. Footer discoverability remains an explicit open presentation
issue for a separate shared integration; it is not hidden by these passes.
