# Spatial keyboard betting and aligned terminal board

Observation mode: **terminal-design**. This change addresses the user's terminal
screenshot and keyboard report. It adds no ordinary browser wager witnesses and
does not change captured fixtures, probabilities, payout ratios or settlement.
The source boundaries and unresolved enabled targets in [SPEC.md](../SPEC.md)
remain authoritative.

## Input requirements

Arrows move through the displayed three-row, twelve-column table. Number centres
select straight bets; boundaries between two numbers select their split; four
number intersections select the corresponding corner. For example, Straight 1
→ Right → Split 1/4 → Up → Corner 1/2/4/5 → Right → Split 4/5 → Up → Straight 5.
Focus movement never reserves money. Enter places one selected chip on exactly
the focused bet; repeated Enter key events cannot create accidental wagers.

The public `betting_anchor` and `navigate_bet` helpers in `app.rs` define logical
geometry independently of terminal size. Each currently supported roster target
has one distinct anchor. Inside centres lie at even lattice coordinates and
splits/corners at intervening coordinates. The zero edge has separate anchors
for zero splits and trios. The bottom rail carries streets and six-number lines;
columns lie to the right, then dozens and outside bets below. Zero trios, first
four and zero split enablement retain their existing inferred status.

Movement prefers the next aligned target in its direction. At sparse outside
rows, vertical movement selects the nearest anchor in the next row. Horizontal
movement at the end of an outside row stays bounded. There is no roster wrapping
with arrows. Tab and Shift-Tab remain explicit full-roster traversal.

The shared **b** menu opens on the same selected bet. Menu highlights update board
focus without debiting; Escape retains that focus, and Enter confirms the bet.
Shared chip selection and mnemonic entry remain available. Normal and reduced
motion use identical focus and accounting semantics. Betting remains locked
during a spin. Mouse regions include supported edges and intersections, which
take precedence over neighbouring number interiors.

## Presentation requirements

Thin aligned grid lines separate fixed-width number cells. Selecting a combination
highlights only its boundary anchor, represented by ◆; it does not wash out all
covered numbers. Accepted wagers place gold ● chips on their own number, edge,
intersection or outside region. Multiple distinct wagers retain separate chips.

At 132×40 and other roomy layouts, a number cell has separate rows for its number,
chip amount and public lightning multiplier. Gold chips and green multiplier
quotes remain visually distinct and can coexist. At 64×22, three-character cells
show the two-digit number and ● chip, while the selected context and **v** book
provide exact cents. A keyed PUBLIC LIGHTNING strip retains number-to-multiplier
identity in this compact layout. Compact cells never replace a chip with a quote.

The wheel panel uses seven rows in roomy layouts and four in compact layouts,
instead of dedicating eight rows to mostly empty stage content. Its source-gated
yellow, chain, double and result reveal semantics remain unchanged. The context
shows a bounded book count and total, with **v** for exact stakes; it avoids an
unbounded inline book and duplicates of the settled result. The shared header
still reports balance, total wagers and selected chip.

## Verification and limits

[The independently authored acceptance tests](../../../tests/roulette_grid.rs)
check all 36 numbered centres through actual directional key events, all 22
corner paths and exact debits, popup/focus continuity, supported terminal geometry,
chip-plus-public-quote coexistence on the existing 37-straight ordinary fixture,
and unique/legal anchor identities. Root integration owns execution, actual REA
process captures and exact candidate admission. A test definition alone is not a
passing execution or full visual qualification.

This is an intentional terminal navigation/layout translation. It does not close
mixed ordinary combination settlement, racetrack/bundle controls, speed modes,
recovery, complete catalog fidelity, EDGE economics or engine integration.
