# Dragon Tiger requirements

The terminal client is local and offline. `src/dragon_tiger/rules.rs` owns rank comparison, outcomes, captured limits and distinct half-return settlement. Shared navigation and presentation own contextual betting, chip menus, card tiles and palette. Game-family capture coverage is independent.

| Requirement | Evidence | Implementation and verification | Unresolved |
|---|---|---|---|
| DT.book: four targets coexist before commitment | Per-click balances and mixed request 17 | `b` opens the menu; d/t/ti/st then Enter places one chip; ordinary replay test | Browser limits, clipping and negative scenarios |
| DT.debit: principal only | $1,000→$996 for four $1 chips; own chipStack | Active, book and balance rows; seven independent denominations | Recovery and malfunction refunds |
| DT.rank: A1…K13, one card per side | Own help and ordinary 8S/4C result 22 | Typed two-card Round/Outcome, public rank gating | Original burn, cut and server randomness |
| DT.main: winner returns twice the stake | Ordinary Dragon $1→$2, result 22 | Exact fixture settlement and keyboard test | Ordinary Tiger win |
| DT.tie: half-main returns, Tie gross 12× | Ordinary 3H/3D returns $0.50/$0.50/$12/$0, result 12 | Separate captured tie replay and exact settlement test | Ordinary Suited Tie win and overlap |
| DT.suited: equal rank and suit pays 50:1 | Own help | Help-derived synthetic equal-identity settlement test | Ordinary confirmation and simultaneous Tie payout |
| DT.public: Dragon face appears before Tiger face and winner | Normal frames 245/250/259 and timestamps | Public-card and outcome gating; per-card TachyonFX; compact/wide privacy tests | Camera and particle translation adapted |
| DT.restore: repeat the book and undo once | Browser $994→undo $998, active $0 | Native `r` and `u` assertions for both fixtures | Browser repeat failure and limit branch |
| DT.session: switching pauses hidden animation | Shared host policy and consumed menu requests | TerminalGame interface; focus and request-consumption test; host keyboard journeys | Final packaged parity |

All nine named focused tests and the host's cross-game keyboard journeys passed. This is focused validation; final packaged parity remains pending. Every target outcome, boundary and special user journey is independently tracked in the ledger. Help-derived and synthetic observations remain separate from ordinary closure. Working/off and point-contract carry are inapplicable to the observed one-hand game.

## Current-build ordinary Tiger evidence

The independently captured9a7ef72b build now has a complete scoped four-target Tiger-win sequence; see [requirements and limits](../../validation/catalog-comparison/dragon-tiger-tiger.md). GameResult.balance is pre-credit99600c in this round, followed by same-account transport99800c and visible empty-board/REBET recovery. Literal target returns0/200/0/0 establish this allocation only. No suited tie, subsequent source rebet/undo, boundary or long-term wallet stability is inferred. The new135-row ledger inherits no older closures.
