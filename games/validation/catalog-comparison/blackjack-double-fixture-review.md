# Standard Blackjack Double fixture review

Independent offline financial, validation and public-reveal source review, 2026-10-13. No source edits, Cargo, Git or browser actions. Only this report was written. No blocking defect found in the reviewed schema 3 fixed Double-win witness. This is a source/fixture/test-design conclusion; test execution and packaged replay require root’s exact-candidate evidence.

## Primary evidence reconciliation

The new public fixture retains the original private observation’s accepted seat 3, Main 100c, extra Double 100c, after-place 99900, after-decision 99800, player 2H/9D plus 9C, dealer 6S/3S plus 9S, and canonical card queue 2H/6S/9D/3S/9C/9S. Its provenance observation SHA matches the private observation bytes. All 14 comparable financial/card/settlement fields checked match that original projection, including two separate transport rows (Main and DoubleDown, 100c principal/200c gross each).

Exact receipt oracle:

- Initial 100000 →99900 after Main 100 →99800 after extra Double 100.
- Total principal 200, aggregate gross 400, net 200, receipt-consistent final balance 100200.
- Native combines the two transport rows into one doubled-hand settlement 200/400/200; it does not claim the browser exposed one row.

The browser’s transient result balance 100200 and later ready balance 100000 remain disputed. The fixture explicitly preserves that discrepancy and labels retention of 100200 and later repeat/undo as terminal adaptations. This is not restored-wallet parity. The original intended seat 2 landed on actual seat 3, adopted before the decision; no exact-seat browser-placement closure is claimed. No Split, Double loss/push or general cash-out pricing evidence is inherited.

The explicit `draw_sequence` is the canonical native card-consumption queue derived from captured opening/player draw/final dealer cards. The original observation already proposed this queue. It is not proof that the reference animation publicly showed each face in that exact interleaved order.

## Schema3 validation

`CaptureFixture::validate` requires schema 3, sole decision Double, no cash-out payload, exactly one player draw, added stake exactly equal to initial stake, and the checked after-place-minus-extra debit. Checked arithmetic separately verifies initial debit, aggregate principal/net and final decision-balance-plus-gross. Invalid game/mode/seat/stake and opening shape reject.

Validation then drives the actual typed `Table`: strict replay queue, Main placement, deal/opening, Player phase, accepted Double, exact accepted debit, dealer completion and settlement. This corroborates eligibility/funds and actual local rules rather than relying only on fixture arithmetic. The final actual player cards must equal opening plus the specified one draw; actual dealer cards must equal the entire supplied dealer list. Consequently an appended unconsumed dealer card cannot be hidden in the queue and admitted. Missing queue cards hit replay exhaustion; strict replay never shuffles/falls back to RNG.

`card_sequence` reconstructs P1,D1,P2,D2,player-draw,dealer-tail and compares the parsed schema 3 explicit sequence exactly. Parse errors, missing/empty/misordered sequence, missing player draw and inconsistent financial values reject. Equal rank/suit cards are intentionally possible in an eight-deck family; this finite fixture validation does not prove a complete shoe reconstruction.

Schema1Stand and schema 2CashOut retain their old shapes. Added fields deserialize absent as empty vectors/zero/None. Those versions explicitly reject nonempty draw/sequence or extra-financial fields. The common probe continues checking their original card and settlement consistency. `recorded_decision` addsDouble without changing the old Stand/insurance/cash-out mappings. Lightning Blackjack retains its own fixture type and Stand-only replay policy; this schema 3 standard-game fixture does not silently expand variant capture coverage.

## Draw sequencing and monetary atomicity

`Table::decide(Double)` checks two-card eligibility and funds, draws the required card successfully **before** additional debit/doubling, appends one card and marks the hand stood. Replay exhaustion therefore does not debit the extra stake. The App advances its recorded-decision cursor only on successful decisions; unsupported decisions reject before reaching the Table. Held Enter is rejected by the existing key-kind guard.

The App records pre-decision visible card counts and starts `Motion::Card`. The typed third card may already exist internally, but public card APIs retain the original two faces until 450ms. Dealer reveal begins afterwards; the existing stage increments disclose the hole and subsequent dealer draw separately. Double’s message now uses the actual accepted balance change and doubled principal, not a guessed chip value. Reduced motion intentionally completes these same public stages immediately without changing the receipt.

A replay is single-use. Initial book must be original one-seat/Main-only principal; alternate recorded decisions do not consume cards. Post-capture repeat/undo preserve local receipt accounting, and another deal is refused without RNG fallback. These are native behaviors, not browser-restored-control execution evidence.

## Test-design review and finite gaps

`ordinary_double_keyboard_debit_draw_privacy_and_transport_settlement` exercises both motion modes and 64×22/132×40, menu highlight without debit, accepted extra principal, forbidden alternate Hit, held confirmation rejection, public third-card and dealer-hole gates, exact receipt/balance, settlement-once and local repeat/undo/no-fallback. `double_fixture_rejects_missing_misordered_unused_cards_and_wrong_additional_money` contains 11 negative mutations and checks schema 1/2 do not silently accept schema 3 finance fields. These assertions are meaningful typed-flow and literal-evidence checks, not merely comparison against the newly added helper itself. This reviewer did not execute them or inspect a new packaged candidate.

Useful additional negative coverage, not blockers for the finite accepted witness: arithmetic overflow inputs; a fully algebraically consistent but insufficient-wallet Double; malformed card spellings; three opening player cards or two player draws; and each forbidden schema 3 field independently injected into both older schemas. Current source should reject these via checked arithmetic, shape/probe or explicit compatibility checks; that is source inference until tested. A full-buffer hidden-card comparison remains provided by existing family tests; the new Double test’s substring checks alone are narrower.

Serde intentionally ignores documentary extras (`settlement_rows`, provenance, public-opening annotations, wallet-visibility metadata, limitations). The loader proves the typed local projection’s consistency, not authentication against those documentary fields or the raw capture. The report/fixture hashes and primary evidence remain necessary for that claim. A mathematically consistent altered fixture is not automatically another observed branch. No current source edit is recommended solely to validate every documentary annotation.

Root admission should bind the exact frozen files below, named nonzero tests, final binary and fresh normal/reduced packaged Double journeys. Keep private-hole/third-card privacy, accepted principal and restored controls separate from the unresolved browser-wallet reversion. This review closes no ordinary coverage ledger or engine/economics gate.

## Reviewed file bindings

| Exact source/fixture | SHA256 |
| --- | --- |
| `src/blackjack/capture.rs` | `37de4f23d1d1552b55fecbd362dbdd3ed256a5a6ac4a282a339b5d4dcfaaf703` |
| `src/blackjack/app.rs` | `b86b3075a0f79dd0d49922620b9d6ad248bdb881efd06f0babc66afe67e20287` |
| `src/blackjack/rules.rs` | `3ac579e15dae03ecf692e34e2c821275c0fb5ff25208f86bc3abd06b835575d0` |
| `tests/blackjack.rs` | `1673ddd90862857a1e95eedc14839c19a36972c39d4496a73c9ba44055059be4` |
| `src/lightning_blackjack/capture.rs` | `8fa291cae4d57186c43d11d420771047cd430811f083e57b796fee7fb5dcd47f` |
| `src/lightning_blackjack/app.rs` | `1be00982edc2f98a6d31cfe09966c0a2af7d4fd10f16dc9a132bdc0e63ab227a` |
| `games/blackjack/fixtures/ordinary-double-win-001.json` | `224292ee225dcbfbc7956540a25e056540408e782875a3104d072a2bb9266d52` |
| `research/evidence/catalog-comparison/blackjack-decisions/ordinary-double-win-001.json` | `6b222a5aecdb9a6e5e116f779bf97ced5ee0b160b8ed62242419c9e2388379be` |
