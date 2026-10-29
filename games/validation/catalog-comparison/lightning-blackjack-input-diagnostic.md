# Lightning Blackjack: trusted input diagnostic

2026-10-14. [Retained evidence index](lightning-blackjack-input-diagnostic.json).
Installed REA 6.2 browser discovery and inspection ran alongside the companion
driver; the installed schema remains separate from newer 6.4 documentation.
This extends the [new-build discovery](lightning-blackjack-new-build-discovery.md).

Seven bounded diagnostic runs retain original CDN bodies, actual frame DOM,
native input geometry, pointer observations and failures. Four complete REA
inspection records are retained. The loaded game remains `2c10175d`, SHA-256
`34339f93ba14d8122eb964180f2586ec51116fa5581f1ff2ef163dffe81e03ec`.
All referenced source bytes and artifact manifests were rehashed.

Root-page mouse input reached the marketing document's iframe element without
reaching the game document. An inner frame has no separate CDP session; attaching
to its owning renderer delivered trusted frame-local pointer events to the actual
canvas, without producing a reservation. These distinguish delivery failures
from the still-unresolved betting-handler/mesh question.

The two initial headed attempts found no X11 window and issued no physical input.
Their browser backend isolation was unconfirmed. The following two explicitly
selected X11 on isolated Xvfb displays and retained native window geometry.
The first physical click arrived approximately 12 pixels above the intended spot.
The second observed native pointer movement, corrected the offset, and checked
the delivered coordinates before pressing. Trusted down/up/click events reached
the actual canvas at local `(371,294)`, but balance stayed $1,000 and total bet $0.
Every run contains zero PlaceBets, Game and Resolved messages.

The passive event listeners make these **diagnostic observations**. They do not
qualify ordinary animation timing. No game state, randomness, wallet or responses
were replaced; no rejected-wager policy or Double restriction is inferred.
There is no new payout, fixture or terminal parity closure.

`LBJ-INPUT-2C-001` remains open. Its next useful investigation is the captured
canvas handler and mesh-picking path, followed by a fresh, uninstrumented ordinary
baseline if native betting succeeds. Repeating root coordinates is insufficient.
Other game work can proceed while this capture limitation remains explicit.

**Capture:** diagnostic partial; ordinary betting on this build unresolved.
**Specification:** input limitation refined; payout rules remain unchanged.
**Terminal:** at diagnostic qualification, all 308 previously admitted native inputs
and the stable executable matched working bytes and Git commit `774ae8fc`.
That check preceded the separate Craps schema5 implementation. It is historical
context, not admission of the later candidate.
**Engine integration:** deferred. The ledger stays 16 verified / 96, with 80 open.
Primary verification only; no independent qualification or full-game completion.
