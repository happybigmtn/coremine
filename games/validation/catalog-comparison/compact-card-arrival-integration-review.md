# Compact Blackjack card arrival integration review

Scope: read-only independent review of shared compact card-label geometry and its standard/Lightning Blackjack consumers. No browser, source, Cargo or Git operations were performed by this reviewer. Only this report was written. The [Double predecessor review](blackjack-double-native-integration-review.md) remains bound to binary38d8f7db and the prior row-wide fallback.

## Current state

Scoped final source/tests and four fresh colored packaged records pass. Binary SHA256 is `6ab579e9b04cdc9c1ce70a2a2e24e249bffdbefc0b1a288d685b145bd7bbda17`; source/tests digest is `cf69627f26a75961e13da45270a23b1166bbe05ee814eb1612403e389ad9d881`. The current candidate guard records177 unchanged inputs,160 named passing tests and exit0 Clippy/build. Retained command-log hashes and the changed source/test hashes were independently checked. Root reports48 kernel-PTY cleanup passes separately; this reviewer did not reexecute that campaign. Full56-process admission remains the integrator's responsibility. Accounting and restored-browser wallet limitations from the predecessor remain unchanged.

## Source review

`presentation::card_labels` allocates stable3×1 slots with one separating cell, wraps before a slot would cross the area's right edge, and clips only a tail when available rows are exhausted. Prefix-only clipping preserves card indices: neither hidden placeholders nor wrapped slots are filtered out and renumbered. Returned Rects are separate, contained regions for the actually rendered prefix; the helper is presentation-only and does not read stakes, game state or outcomes.

For an anonymous `None`, the helper renders `▧` in MUTED regardless of the supplied private card's red/black color. Hidden rank/suit do not select a different label, width, color or geometry. Public labels use their supplied semantic RED/WHITE, so the previous all-WHITE compact fallback no longer discards public red suits. Three cells also fit a ten label. Both compact consumers share this helper and enumerate the returned prefix into their existing seat/hand/card-area identities; neither creates a new game-rule or accounting authority.

Standard App arrival routing retains previous public counts, advances only after the card gate, and pulses newly public card indices using the distinct stored rectangles. Lightning reuses the standard App's card visibility and effect manager. Resize clears the manager and geometry; render reconstructs fresh geometry and does not by itself arm a face effect. Existing hidden-hole/privacy and reduced-motion boundaries remain in force.

The changed fixed-slot spacing is a deliberate terminal layout adaptation. It makes the third compact face's coordinate differ from the predecessor; verification must derive the actual new anchor from fresh buffers/PTY frames rather than assume the old(7,11) coordinate. Long-hand/split tails that exceed the available rectangle remain clipped according to existing layout capacity; this increment does not claim arbitrary-hand pagination.

## Focused rendered-cell tests

The three named tests in `tests/card_arrivals.rs` appear as actual passes in the retained full160-test log. Their assertions were independently read:

- `captured_double_new_card_pulses_alone_preserving_red_suits_then_expires` uses the ordinary standard Double fixture at64×22, checks persistent RED opening cards, separate stable rectangles and a MUTED anonymous third slot, then GOLD only on the newly public9C. After230ms rendering it checks newWHITE/oldRED, stable80×24 redraw after resize, and immediate reduced RED/WHITE.
- `lightning_compact_new_card_uses_same_isolated_regions_and_public_colors` independently exercises the sibling consumer's synthetic Double arrival, separate rectangles, oldRED/newGOLD→WHITE and stable80×24 colors. It correctly labels Lightning Double economics/provider legality as unresolved ordinary-capture branches.
- `wrapped_compact_card_slots_keep_tens_and_concealed_identity_private` compares complete RED-versus-WHITE private-color buffers, requires identical anonymous MUTED appearance, exact four wrapped Rects, a complete10♠ and a public RED A♥.

The tests prove new-black arrival, public-color preservation, finite effect expiry, wrap geometry, concealed-color independence and stable redraw after resize. They resize after expiry; they do not themselves execute mid-fade cancellation. Source `resized` clearing of the manager/geometry was inspected. Empty/narrow/zero-height and tail clipping are straightforward guarded source branches, but they were not added as executed assertions here. These finite limits are recorded instead of claiming a broader test surface.

## Fresh packaged capture and color verification

Canonical artifacts are retained under `research/evidence/terminal/blackjack-double-journey-v1`. All four REA6.2 manifests select the final binary, explicit `NO_COLOR:''`, casino theme and intended64×22/132×40 normal/reduced configuration. All exit0 and report no truncation. They contain874 rendered frames in total. Current ordinary Double fixture SHA256 remains `224292ee225dcbfbc7956540a25e056540408e782875a3104d072a2bb9266d52`; rules/accounting are unchanged.

| Actual record | Frames | SHA256 |
| --- | ---: | --- |
| `native-blackjack-double-64-normal.json` | 299 | `aa92bb4235119ef0a4e28d5d847455eb744d715f40e8af204984ec948fd0e4e8` |
| `native-blackjack-double-64-reduced.json` | 126 | `8072d917124274f268abd9e5500ca80958eb7bb54201587d033757ebf80b7779` |
| `native-blackjack-double-132-normal.json` | 317 | `bf543ba4dbc16553bfeb57119ea29db41bdfb57a1ff44a7359b52824006ff511` |
| `native-blackjack-double-132-reduced.json` | 132 | `81b332c12f131b2cafe08e212d04eb9f89243a00244b80f13ee92845c3554cef` |

Actual ANSI reconstruction with xterm's headless terminal proves both incoming-red and incoming-black isolation. The new compact anchors are2♥(1,11),9♦(5,11),9♣(9,11):

| Native normal event | First visible / intermediate / expired frames | Arriving face foreground | Earlier public foreground |
| --- | --- | --- | --- |
|64×22 incoming9♦|86/2420ms →89/2520ms →95/2730ms|`#daa56b` → `#dc775f` → RED`#dc695c`|2♥ remains RED throughout|
|64×22 incoming9♣|135/3970ms →138/4080ms →144/4280ms|`#dcc590` → `#e6dfc8` → WHITE`#ebe6d6`|2♥ and9♦ remain RED throughout|
|132×40 incoming9♦|101/2400ms →104/2510ms →110/2720ms|`#daa46b` → `#dc765f` → RED`#dc695c`|2♥ remains RED throughout|
|132×40 incoming9♣|150/3950ms →153/4060ms →159/4270ms|`#dcc692` → `#e7e0ca` → WHITE`#ebe6d6`|2♥ and9♦ remain RED throughout|

Wide tiles preserve both public labels on each card while their existing overlapping stack geometry adjusts for the third face. That is unchanged wide presentation, distinct from the new compact helper. Hidden dealer backs remain MUTED`#7d978f` during the inspected player arrivals. Complete reduced frames at+100ms/+300ms show stable RED2♥/9♦ and WHITE9♣ at both sizes; raw frames at a shared timestamp can be incomplete PTY repaint chunks, so partial serialized frames were not treated as a new application state or future-card leak.

All four journeys still show accepted additional100c, principal200c, public player9C before dealer3S/9S, gross400c/net200c/final100200c, restored controls and finite replay. At64×22, final actual frames242/7560ms(normal) and75/1940ms(reduced) retain visible$2 stake, all public cards, balance$1002/active0/returned$4/net$2 and the wrapped independent WIN receipt. Shared-slot spacing remains compact and readable. Rebet/undo retain their earlier declared native behavior and do not create a second settlement.

Each capture reports `owned_process_group:'verified'` and temporary-root removal. Both wide records additionally retain ambient `/proc/*/environ` EACCES entries in `unverified_processes` (one in normal, two in reduced). These are finite ambient process-inspection limits; this review verifies the reported owned-group cleanup and does not claim complete inspection of every host process. The separately reported48 kernel-PTY campaign is bound by root.

Changed file SHA256 hashes match the guard: shared presentation `b0adec74e99d2470ca7521bf21fd3dafae38e6c82931b2815d308f59b76dfe6f`; standard UI `9d180d220aa7f66f6389e2384ac609e3abddef9f12e33a64b77e38352495ba11`; Lightning UI `7916e8edd21db578b3e28cffc337dc14b949edacb058506b8cea35180cdc9cdc`; focused tests `486b369e224ddbbf42d911ce5263d09ba44385e030788efea6c27b4b5a5cb2c2`.

## Unchanged evidence limits

Ordinary source-card order and outcome receipts remain the reference evidence; synthetic cell tests establish native isolation/privacy only. Native220ms fades, stable slots, reduced motion and resize behavior are deliberate presentation choices, not a claim of exact Evolution camera motion. Standard Double retains the receipt-consistent100200c and the unexplained ordinary ready-wallet100000c discrepancy remains open. No additional capture case, restored-wallet parity, variant payout policy, PaperRNG economics or onchain authority is closed by this helper.
