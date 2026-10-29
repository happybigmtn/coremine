# Ordinary working mixed ticket: captured and carried through the terminal

The actual `rngcraps.6bbff499` iframe now has one complete five-wager ticket,
with separately witnessed placement debits, three fresh rounds, fractional
credits, losses, removal, final wallet and restored controls. This closes eleven
narrow rows in the independent build ledger: **63 verified / 1,325; 1,262 open**.
The historical build ledger remains separate. Full visual parity is incomplete.

[Source index](craps-working-mixed-evidence.json) binds all six attempts,
4,516 timestamped baseline frames and 156 loaded-script records to retained
private artifacts. The successful sixth attempt contributed 1,851 frames and
all three submitted rounds. The five failed attempts submitted no rolls and stay
failed. Installed REA **6.2.0** wrapper/domain schemas were checked separately
from **6.4.0** source documentation. Actual REA browser observations accompany
the companion driver's scene-specific canvas and native-widget actions.

The browser baseline used normal motion and allowed service workers. Passive
network/DOM/frame recording did not patch timers, RNG, responses or game state.
Each canvas action used current scene geometry and verified the exact target
and independent 50¢ debit. Native Roll readiness required visible/enabled current
controls, hit testing and an attributable outgoing request; outcome readiness
required a fresh round identity and matching dice, book and wallet.

## Observed ticket and terminal equivalents

| Requirement / source observation | Terminal interaction and state | Verification / limits |
| --- | --- | --- |
| `REQ.control.off-come-out.availability/operate`: enabled During Come Out switch; initial false explicitly toggled true then false | `s`, `b`, `b`, Esc; named OFF policy and unchanged cash/book | Actual protocol receipts, visible `aria-checked` and subsequent fresh policy; native settings frames and test. Persistence/defaults unqualified |
| Five independent 50¢ placements: Win 4, Win 6, Lose 5, Hard 8, Pass | `b w4 Enter`, `b w6 Enter`, `b l5 Enter`, `b h8 Enter`, `b p Enter`; target chips and exact book | Five separate debits from $1,000 to $997.50; wide board displays all chips. Compact pagination deliberately hides other families |
| `REQ.pass.point-9-travel`: fresh 3+6; point 9, all five stakes held | Space; public dice, Pass own/table point 9, retained $2.50 book, $997.50 cash | Continuous input replay; normal reveal precedes accounting, reduced motion separately checked |
| `REQ.pass.point-9-neutral`; `REQ.win.6.matching-total/fractional-rounding`: fresh 1+5; Win 6 removed and other four held | Space; Win 6 return originates at its board target, central `YOU WIN $1.08`, net +$0.58, own/table point 9 | Raw source gross $1.0833; credited $1.08; final $998.58 cash / $2 active. This stake/outcome only |
| `REQ.lose.5.seven/fractional-rounding`; Win 4 / Hard 8 seven; `REQ.pass.point-9-seven`: fresh 2+5 | Space; Lose 5 return, three named losses, point OFF and empty book | Raw Lose 5 gross $0.8125; credited $0.81. Final roll net −$1.19; final cash $999.39 |
| Source winner emphasis celebrates gross even on negative mixed net | Central gold `YOU WIN $0.81`; separately visible red net −$1.19 and loss receipt | Actual compact and wide frames compared. Gross and net remain distinct |
| Source final `LAST WIN $0.81`, empty active book and restored controls | Returned $0.81 is receipt; active table $0; finite replay reports exhaustion on another Space | No fourth outcome invented. Local rehearsal is a separate mode |

The complete ticket's actual net is **−$0.61**: $2.50 debited, $1.89 returned,
no unresolved stake. Its fixture is
[ordinary-working-mixed-6bbff499.json](../../craps/fixtures/ordinary-working-mixed-6bbff499.json).
Existing schema 5, settings, board chips, point travel and return/loss effects
carry this behavior; this increment changes no production payout policy.
Intermediate settings actions are enforced by native scenarios/tests; initial
and final false in the fixture alone do not require the two intermediate toggles.

## Animation comparison and deliberate adaptations

Retained round-two browser frame `01443.jpg` at +6,989 ms shows the angled table,
large dice and central $1.08 winner emphasis; `01485.jpg` at +8,988 ms shows the
restored chip rack, four carried wagers and `TOTAL BET $2`. Their exact hashes
are retained in the private motion-frame selection and source artifact manifests.
These samples demonstrate a cadence difference; they are not exact transition
boundaries or a measurement free of capture overhead.

The terminal uses flat cell geometry, bounded chip travel, public reveal at 1 s,
settlement at 1.4 s and restored input at 2.4 s. Reduced motion restores immediately.
Actual terminal frames show the Win 6 return chip at its origin and both gross
win captions with correct separate net. Wide layout preserves the four remaining
target chips and Pass point 9. Compact layout paginates the board and can hide
the Lose 5 origin. Camera motion, physical chip collection, dice impact and source
cadence remain **adapted or unresolved**, not visually equivalent.

## Failures, qualification and remaining scope

The failed attempts exposed stale last-round state after a setting command,
an incorrect assumption about initial policy, a changed drawer-close selector,
a locator navigation timeout and an unresolved Roll-readiness timeout. None
establishes a disabled Roll rule. The successful run validates current controls
and request receipt. Initial policy variation across fresh profiles remains an
unanswered default/persistence question. Tutorial and synthetic observations
do not close ordinary rows.

[Primary review](craps-working-mixed-review.json) and
[exact-candidate admission](craps-working-mixed-admission.json) bind **279 tests,
40 actual installed-REA process captures, 417 semantic checks, 43 actual SGR
readbacks and 48 kernel TTY cases**. All 36 predecessor journeys were rerun on
the rebuilt executable; counts are not inherited from its predecessor. Four
new journeys cover 64×22 / 132×40 and normal / reduced motion. Synthetic wrong
policy, 109¢/82¢ credit and stale Win 6 probes reject before a replay outcome
can be misconsumed. Failed verifier evidence is retained. Review is primary,
not independent certification.

| Completion state | Current result |
| --- | --- |
| Capture | Complete named ordinary ticket; full build coverage partial, 63/1,325 |
| Specification | Named interactions/states/effects mapped; omissions above explicit |
| Terminal validation | Named slice passes on exact candidate; full eleven-game fidelity open |
| Engine integration | Deferred; PaperRNG, EDGE economics and onchain authority unchanged |

Win 4 positive payouts, Hard 8 hard/easy resolutions, other Lose/Win targets,
other stakes and rounding boundaries, working persistence, retention operations
and physical reveal fidelity still need independent evidence.

Run the verified ticket from the repository root:

```bash
target/evolution-terminal-verified --game craps \
  --replay games/craps/fixtures/ordinary-working-mixed-6bbff499.json
```

Operate the settings and five bet mnemonics above, then Space once per round.
Use `target/evolution-terminal-verified` without arguments for the game selector.
