# Contextual betting guidance

Mode: **terminal-design**. This batch changes inline guidance and control
visibility. It does not add ordinary source observations, change wager membership,
payouts, lightning probabilities or disclosure timing.

Before the first spin, the wheel area explains that number centers are Straight
bets, edges are Splits and four-number intersections are Corners. This is an
inline hint; it does not interrupt input or reserve credits. Arrows/hjkl remain
immediate focus movement, with Enter alone placing the selected chip. The existing
bet menu and mnemonics remain available.

The selected context lists the exact covered number set, current stake and actual
next debit. A large chip near a target limit previews the smaller accepted amount.
An unaffordable, capped or otherwise illegal placement says **Enter blocked** and
shows the existing legality reason. A saturated target now reports its target
limit, instead of incorrectly describing its clamped zero increment as a minimum
stake error. Rejected actions do not reserve funds.

The wheel heading states **LIGHTNING: STRAIGHTS ONLY**. While a round is active,
its number and lightning remain behind the existing ordered public gates. Once
the round completes, quotes and the result are labeled **LAST LIGHTNING** and
**LAST RESULT**, including while a new wager book is being composed. Starting the
next round clears those old public projections until that round's own reveals.
A retained quote never promises that the next bet receives the same multiplier.

The compact four-line context prioritizes selected cost, exact covered numbers,
action feedback or settlement totals, then public/last lightning. Current total
stake remains in the persistent balance header; the exact active book remains on
v. Wide layouts retain the additional book count, ordinary ratio and history.

The final compact row keeps **v book/results · V receipt · ?** entirely left of
the shell's global controls. The preceding row retains movement, betting, chip
and spin controls. The optional ? guide explains geometry, input, receipts,
straight-only lightning, additive chain/double feedback and once-only skip or
reduced-motion settlement in sixteen readable lines. Esc closes; opening or
closing the guide never bets or changes accounting. There is no new tutorial
state, outcome, persistence or authority.

Focused checks cover every supported target's complete member list at64×22,
geometry focus/cost at64×22 and132×40 in normal/reduced motion, help entry/exit
without a debit, the combined game/shell footer, partial-to-limit cost and
rejected placement, and previous-round labels while the next outcome is hidden.
The existing ordinary37-target and synthetic accounting/reveal checks remain
required. [The scoped evidence index](../validation/guidance-20261014.json) records
26 focused passes and two REA6.5 guidance/ordinary-receipt journeys on common
executable SHA256 `0245dc171dec88f8b5d430f38fadd65e1594805915f87ba85eb1dc72927ee5cc`.
Actual compact/wide PTY images were inspected; text previews omit colors. Older
campaigns retain their own executable/source identities, and common catalog
admission remains coordinator-owned.

Capture/specification/full visual parity remain partial. No enabled-target or
ordinary settlement case is closed by these terminal guidance checks. PaperRNG
integration remains deferred.
