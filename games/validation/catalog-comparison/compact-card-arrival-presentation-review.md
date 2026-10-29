# Compact card arrival: independent successor presentation review

Reviewed offline on 2026-10-13. The compact whole-row pulse and lost red-suit color documented in [the predecessor review](blackjack-double-presentation-review.md) are corrected in the reviewed candidate. Actual normal-motion terminal frames now isolate new red and black arrivals while preserving earlier cards. No browser, source, Cargo, ledger or Git actions were performed; this report alone was written.

The predecessor report remains unchanged at SHA `6c5ba8f36a19712c98388372ada12875d2a801e3d988c4b54287f8c3299fd341`, bound to binary `38d8f7db…`. Its four process records now reside under `research/evidence/terminal/blackjack-double-journey-v1/before-compact-card-fix/`; the predecessor's recorded hashes identify those historical bytes. The new root-level records below are the successor, not replacements for historical evidence.

## Exact successor custody

Independently hashed current binary: `6ab579e9b04cdc9c1ce70a2a2e24e249bffdbefc0b1a288d685b145bd7bbda17`. All four new installed-REA **6.2.0** process manifests identify that executable. [candidate-before.json](../../../research/evidence/terminal/blackjack-double-journey-v1/candidate-before.json) records source/test digest `cf69627f26a75961e13da45270a23b1166bbe05ee814eb1612403e389ad9d881`; all **177** actual files still match [inputs-before.json](../../../research/evidence/terminal/blackjack-double-journey-v1/inputs-before.json). Inspection of the retained Cargo log finds **160 passing tests**, including the ordinary Double keyboard test and all three named card-arrival tests. Clippy/build logs are owner execution evidence; this reviewer did not run them. Full catalog process admission is the owner's separate boundary and is not inferred from these four records.

| Fresh record under `research/evidence/terminal/blackjack-double-journey-v1/` | Frames | SHA256 |
| --- | ---: | --- |
| `native-blackjack-double-64-normal.json` | 299 | `aa92bb4235119ef0a4e28d5d847455eb744d715f40e8af204984ec948fd0e4e8` |
| `native-blackjack-double-132-normal.json` | 317 | `bf543ba4dbc16553bfeb57119ea29db41bdfb57a1ff44a7359b52824006ff511` |
| `native-blackjack-double-64-reduced.json` | 126 | `8072d917124274f268abd9e5500ca80958eb7bb54201587d033757ebf80b7779` |
| `native-blackjack-double-132-reduced.json` | 132 | `81b332c12f131b2cafe08e212d04eb9f89243a00244b80f13ee92845c3554cef` |

Together these contain **874 actual xterm rendered frames**. Each exits0 and reports no truncation, an owned process group verified, and temporary root removed. The 132-column records additionally list processes whose `/proc/.../environ` reads failed with EACCES; their identity is not established by those entries. Cleanup evidence is specifically for the owned group, not a claim about every ambient process.

## Actual cell colors and spatial isolation

I decoded serialized xterm cursor positions and SGR foreground/background states and compared rank **and suit** cells with their rendered lines. Coordinates below are zero-based and derived from these new scenes. Native palette RED is `(220,105,92)` and WHITE is `(235,230,214)`. Interpolated arrival colors reflect the first recorded animation frame; they need not equal exact starting GOLD because rendering advances the effect before capture.

Compact64×22 uses stable shorthand anchors **2♥(1,11),9♦(5,11),9♣(9,11)**. Each has an independent3×1 area, with a separating cell. Before publication the same slot holds anonymous `▧`; adding a third card preserves the first two positions.

| Witness | First visible frame/color | Expired frame/color | Earlier-card observation |
| --- | --- | --- | --- |
| Compact opening red9♦ | seq86 /2420ms; `(218,165,107)` | seq92 /2620ms; RED | 2♥ remains RED through the arrival |
| Compact Double black9♣ | seq135 /3970ms; `(220,197,144)` | seq141 /4180ms; WHITE | 2♥ and9♦ remain RED through the arrival |
| Wide opening red9♦ | seq101 /2400ms; `(218,164,107)` | seq106 /2580ms; RED | Existing2♥ remains RED, including both tile labels |
| Wide Double black9♣ | seq150 /3950ms; `(220,198,146)` | seq155 /4130ms; WHITE | Existing2♥ and9♦ remain RED |

The compact black fade progresses through `(223,208,168)`, `(227,216,186)`, `(230,223,200)`, `(233,227,209)` and `(235,230,213)` before WHITE. The red opening fade progresses toward RED rather than WHITE. Both rank and suit agree. The predecessor's old-card repulse is absent. Wide tiles still preserve their intended overlapping-stack layout when the third card arrives; their public labels remain visible and only the new card receives this arrival pulse.

Both reduced-motion records immediately render red2♥/9♦ and white9♣; neither replays an arrival pulse. Stable compact and wide final frames preserve those suit colors. Reduced motion intentionally still skips the staged debit/message/reveal display described in the predecessor report. This correction does not turn reduced mode into a staged reveal equivalent.

## Privacy, principal and readiness regression check

No9♣, hidden3♠ or later9♠ appears before Double confirmation in any fresh record. Normal motion preserves public player11 and hidden third card until9♣/20 publication, then later dealer3♠ and9♠, then settlement. Actual first observations are:

| State | Compact normal: seq /ms | Wide normal: seq /ms |
| --- | --- | --- |
| Additional principal accepted: balance99800c | 120 /3500 | 135 /3500 |
| Added$1.00 /hand$2.00 message | 121 /3500 | 137 /3500 |
| Player9♣ | 135 /3970 | 150 /3950 |
| Dealer-hole3♠ | 152 /4550 | 166 /4510 |
| Dealer9♠ | 186 /5700 | 199 /5630 |
| Credited100200c | 203 /6270 | 216 /6190 |
| Betting restored | 240 /7490 | 252 /7410 |

Decision-menu highlighting still leaves99900c/active100c until Enter. Final frames show balance100200c, active0, gross400c/net200c and restored controls. Native repeat restores only the original Main100c (balance100100c), undo refunds it (100200c), and another Space refuses a second round without RNG fallback. Both reduced modes preserve these totals, refund and finite replay checks. Partial terminal snapshots during an immediate reduced completion can update dealer and player regions in different output chunks within the same time bucket; these do not demonstrate an early card leak or an independent ordered reduced animation.

## Shared implementation and test boundary

[presentation::card_labels](../../../src/presentation.rs) owns display geometry and face styling only. It assigns individual3×1 regions at4-cell steps, wraps when needed, accommodates `10♠`, and uses MUTED for `None` regardless of the supplied hidden card color. [Blackjack](../../../src/blackjack/ui.rs) and [Lightning Blackjack](../../../src/lightning_blackjack/ui.rs) use this same helper. Rules, card eligibility, debits, fees and settlement stay outside it.

The three passing [rendered-cell tests](../../../tests/card_arrivals.rs) provide complementary local evidence:

- `captured_double_new_card_pulses_alone_preserving_red_suits_then_expires`: captured fixed queue; isolated areas, hidden placeholder, old reds/new GOLD→WHITE, expiry, resize and reduced colors.
- `lightning_compact_new_card_uses_same_isolated_regions_and_public_colors`: **synthetic** Lightning Double draw; geometry/style/expiry/resize only. It supplies no ordinary Lightning Double economic or eligibility witness.
- `wrapped_compact_card_slots_keep_tens_and_concealed_identity_private`: wrapped ten-valued labels and whole-buffer equality with different concealed colors; local presentation validation.

Actual successor process evidence here covers standard Blackjack's ordinary-derived fixed Double projection in the casino theme. It does not independently verify a Lightning Double provider branch, new split outcome, every theme/motion combination, or a resized real-process animation. The shared helper adoption and local regression tests are kept distinct from ordinary source capture.

| Reviewed source/fixture | SHA256 |
| --- | --- |
| `src/presentation.rs` | `b0adec74e99d2470ca7521bf21fd3dafae38e6c82931b2815d308f59b76dfe6f` |
| `src/blackjack/ui.rs` | `9d180d220aa7f66f6389e2384ac609e3abddef9f12e33a64b77e38352495ba11` |
| `src/lightning_blackjack/ui.rs` | `7916e8edd21db578b3e28cffc337dc14b949edacb058506b8cea35180cdc9cdc` |
| `tests/card_arrivals.rs` | `486b369e224ddbbf42d911ce5263d09ba44385e030788efea6c27b4b5a5cb2c2` |
| Standard Double fixture | `224292ee225dcbfbc7956540a25e056540408e782875a3104d072a2bb9266d52` |

The fixture and its original source/receipt provenance are unchanged. Ordinary capture remains a scoped Double-win transaction with the intended-seat mapping and restored-wallet discrepancy unresolved. Source transport100200c still conflicts with ready-visible100000c; native retains receipt-consistent100200c as an explicit adaptation. Native pacing and aggregated settlement also remain adaptations. This review closes the predecessor's **local compact card-color/arrival-isolation defect for this candidate**, changes no ordinary coverage IDs and asserts no full game parity, economics or engine integration completion.
