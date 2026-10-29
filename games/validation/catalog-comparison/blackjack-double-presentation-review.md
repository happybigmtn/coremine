# Blackjack Double: independent terminal presentation review

Reviewed 2026-10-13, offline, against the four fresh installed-REA 6.2 process records. No browser, Cargo, source, ledger or Git actions were performed. This report alone was written. The reviewed fixed Double-win transaction reconciles and the normal-motion client preserves card privacy and ordered publication. Compact card coloring and arrival isolation have a presentation gap described below. This does not establish full Blackjack parity or resolve the source's restored-wallet conflict.

## Candidate and evidence custody

The executable was independently hashed as `38d8f7db41ad34d68a7cbb29693c1809f82c25581edf44d46f1809e41c05bc2c`. It matches all four record manifests and [candidate-before.json](../../../research/evidence/terminal/blackjack-double-journey-v1/candidate-before.json), whose source/test digest is `8d9ac0f2b8e62005904dade631f59a2415411222b6355849ebeb1e98d06b0e91`. All 176 entries in [inputs-before.json](../../../research/evidence/terminal/blackjack-double-journey-v1/inputs-before.json) still match their actual files. The retained Cargo log contains 157 passing tests, including the named `ordinary_double_keyboard_debit_draw_privacy_and_transport_settlement`; Clippy/build logs finish successfully. These are inspected owner execution records; this reviewer did not rerun them.

Each following fresh process exits 0, reports no truncation, verifies its owned process group and removes its temporary root. Together they contain **868 actual xterm rendered frames**. All are bound to the executable above. Earlier runs under `before-provenance-path-fix/` are historical evidence, not admission for the corrected fixture.

| Record under `research/evidence/terminal/blackjack-double-journey-v1/` | Frames | SHA256 |
| --- | ---: | --- |
| `native-blackjack-double-64-normal.json` | 297 | `15a7f8be7c334515e433da4115b8a5bdd929793d8a4178504fb763377dcfb146` |
| `native-blackjack-double-132-normal.json` | 310 | `fc23ef9ce5a9fc0842b942a025c4f1e3438561d4f15d82a27311e6ac4f8570c8` |
| `native-blackjack-double-64-reduced.json` | 125 | `ac9f85a97a2b48c527b1a2e3eaad12a07985f0f124dc6282f7b918d95e414b03` |
| `native-blackjack-double-132-reduced.json` | 136 | `96a0b30b116eeeeb3b48e17ea1e4697c6a33f00a7718f339941f34a54097022b` |

The [public fixture](../../blackjack/fixtures/ordinary-double-win-001.json) is `224292ee225dcbfbc7956540a25e056540408e782875a3104d072a2bb9266d52`. Its documentary frame paths now identify source result `session-1/frames/00574.jpg` and restored `00595.jpg`, with separate frame hashes/timestamps. The existing [fixture review](blackjack-double-fixture-review.md) independently reconciles this projection with the ordinary receipt. This presentation review reuses that admitted source provenance and directly reviews the new native frames; it does not represent a fresh ordinary browser capture.

## Keyboard and accounting findings

The actual journey is `b → m → 4 → Enter`, Space, `b → d → Enter`, then local `r`, `u`, another Space and quit. Typing/highlighting Double leaves balance $999.00 and active $1.00 unchanged. Acceptance in normal motion visibly changes them to $998.00 and $2.00, including the contextual message **“Double · added $1.00 · hand $2.00”** and the hand-4/active-book stake. These amounts remain legible at 64×22 and 132×40. Wager principal is represented by labeled amounts in its hand region and active book; this is a terminal representation, not an animated physical chip-stack equivalence claim.

The fixed receipt is initial 100000c → Main debit 100c →99900c → Double debit 100c →99800c → gross 400c →100200c. Native aggregate principal is 200c and net is +200c. Final frames expose `Balance $1002.00`, `Active $0.00`, `Returned $4.00`, `Net $2.00`, hand WIN, and `BETTING RESTORED`. This matches the **transport accounting** projection. Provider Main and DoubleDown returns of 200c each become one native doubled-hand receipt; the source's intermediate credit ordering is deliberately aggregated.

Repeat debits only the original Main 100c, yielding $1001.00/active $1.00; undo refunds it to $1002.00/active $0.00. Another Space visibly refuses a new round with “Capture replay complete; restart to replay without RNG fallback”; round stays 1. The process records witness these local controls. Browser REBET was visible but not executed, so repeat/undo behavior is **local-only**, not ordinary reference parity. The named typed test additionally checks ignored held-key confirmation, unsupported Hit before Double, settlement once, and finite queue rejection; those cases are synthetic local validation, not additional browser witnesses.

## Actual public reveal and animation

I inspected `rendered_frames.lines` and decoded the serialized xterm cursor/SGR states into cell foreground/background values. No future 9♣, dealer-hole 3♠ or later dealer 9♠ appears before confirmation in any of the four records. Normal-motion publication first shows only 2♥/9♦, total11 and dealer upcard6♠; the third-card placeholder does not disclose total20. It then publishes 9♣/20, later hole3♠/dealer9, later9♠/dealer18, and only then credits gross. Recorded time buckets are observations of a running process, not proof of exact provider animation timing.

| First observed state | 64 normal: sequence / ms | 132 normal: sequence / ms |
| --- | --- | --- |
| Added-principal message | 119 /3500 | 133 /3510 |
| Player9♣ | 133 /3980 | 146 /3970 |
| Dealer-hole3♠ | 150 /4550 | 162 /4530 |
| Dealer9♠ | 184 /5710 | 195 /5660 |
| Credited balance100200c | 201 /6280 | 212 /6220 |
| Betting restored | 238 /7510 | 248 /7450 |

The source gates in [app.rs](../../../src/blackjack/app.rs) are 450ms player arrival, 550ms dealer stages and a 1200ms settlement hold. They are **native pacing adaptations**. The 132-column arrival is spatially isolated: first9♣ foreground `(220,198,146)` at sequence146 transitions through lighter values to casino WHITE `(235,230,214)` by sequence151/4140ms. Existing2♥/9♦ stay RED `(220,105,92)`. Both visible locations of the new card's rank/suit in its tile receive the pulse; old cards remain stable.

**P2 presentation gap: compact shorthand lacks per-card geometry and suit colors.** At64 columns, [ui.rs](../../../src/blackjack/ui.rs) registers the same entire shorthand rectangle for every card and renders the joined string in WHITE. Consequently, at sequence133/3980ms all three labels—old2♥, old9♦ and new9♣—have foreground `(220,197,144)` and fade together to WHITE by sequence143/4310ms. Existing red cards are repulsed, contrary to the wide view's new-card-only behavior. Reduced compact final cards also remain WHITE, including red suits. Privacy and money remain correct. A targeted correction should assign individual compact card spans/areas and red-suit styles, then bind fresh compact rendered frames; otherwise explicitly retain this as an unresolved visual adaptation. The current named financial/privacy test does not assert these actual cell colors.

Reduced motion reaches the final state at confirmation (64: sequence64/1710ms;132:75/1700ms) with the same receipt, final cards and restored controls. It omits the visible $998.00/$2.00 intermediate state, added-principal message and staged reveal. Decoder snapshots can contain partially written regions during the same time bucket, including dealer regions before the player region has been updated; these are intermediate terminal output snapshots of one immediate completion, not a pre-decision leak or independent ordered reduced reveal. All subsequent stable frames agree. Reduced motion is therefore **verified final-state/accounting equivalence**, not staged-animation equivalence.

## Coverage boundary and unresolved source behavior

[bind-blackjack-double.py](../../../scripts/bind-blackjack-double.py), SHA `6a0c449cefca86405318ade84f82695a6cb12df7c73e0224dc6140ea41fa450f`, allows only:

- `bj.targets.hand-4.main.enablement`
- `bj.targets.hand-4.main.single-chip-debit`
- `bj.main-outcomes.hand-4.main.win`
- `bj.transitions.active-hand.double-win`

That scope is appropriate for the witnessed **actual accepted seat3 (hand4)** transaction. The original intended seat2 landed elsewhere; target identity adopted after acceptance does not verify exact intended-seat mapping. No other seats, Split, Double loss/push, insufficient funds, mixed side book or Lightning Blackjack branch is inherited. Requirements BJ-DB-01 through04 link to this transaction/projection; they do not justify whole-game completion. The binder keeps completed ordinary journeys at two and records the wallet exception explicitly.

The reference briefly displays100200c at result, then100000c when ready, despite two100c debits and two200c transport payouts plus later wallet version5 reconciling100200c. Retaining100200c in native is a **deliberate financial adaptation pending unresolved capture**, not proof of stable reference wallet parity. Native controls restore; the complete ordinary Double restored-wallet journey remains open. Next decisive ordinary capture is a receipt-linked Double outcome with stable late visible wallet and an executed restored control, preserving contradictory receipts if it repeats.

Capture: scoped ordinary Double-win transaction verified; intended-seat mapping/restored wallet incomplete. Specification: fixed receipt/public projection bound; general branches and exact visual timing incomplete. Terminal validation: four fresh candidate-bound process records verify accounting/privacy/readiness, with compact presentation gap and reduced adaptations above. Engine integration/economics/onchain: deferred. No full catalog admission or overall parity percentage is asserted here.

## Source bindings and retained failures

| Reviewed file | SHA256 |
| --- | --- |
| `src/blackjack/app.rs` | `b86b3075a0f79dd0d49922620b9d6ad248bdb881efd06f0babc66afe67e20287` |
| `src/blackjack/capture.rs` | `37de4f23d1d1552b55fecbd362dbdd3ed256a5a6ac4a282a339b5d4dcfaaf703` |
| `src/blackjack/ui.rs` | `f5b827335964169737c5858dbc2b2ba1d5f37e734db08972ba836e823ba54bfd` |
| `tests/blackjack.rs` | `1673ddd90862857a1e95eedc14839c19a36972c39d4496a73c9ba44055059be4` |

The schema3 explicit queue `2H,6S,9D,3S,9C,9S` is a finite actor-bound native consumption projection, not recovered provider RNG chronology. Checked debit/gross/net arithmetic and a real typed Table replay validate the claimed result. Documentary settlement/provenance extras are not authenticated by serde; exact fixture/source evidence hashes remain necessary. The 11 negative fixture mutations meaningfully reject missing/misordered/unused cards and wrong principal/settlement. [initial-test-failure.md](../../../research/evidence/terminal/blackjack-double-journey-v1/initial-test-failure.md) preserves an initially mistaken negative case: replacing9C with8C still wins, so unchanged400c gross was valid. The corrected losing2C mutation now fails correctly. That was a test-oracle correction, not a privacy or payout defect. Pre-documentary-path-fix process records remain separate from the four final records bound above.
