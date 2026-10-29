# Deferred authority adaptation

The Evolution-style Lightning Baccarat slice is stage one. It owns a synthetic local eight-deck shoe, a typed five-target wager book,20%fee accounting, Lightning identity/multiplier matching and public presentation. Shared Ratatui/TachyonFX code owns only display/input primitives and lifecycle.

PaperRNG/papertrade economics and onchain functionality remain deferred until all eleven reference clients are built. No PaperRNG files or engine authorities were changed. Later mapping must identify wager roster, fee/cost model, Banker returned-principal commission, payout cap/allocation (locally AUTHORED pro-rata), random selection distribution (locally AUTHORED `lightning-baccarat/authored-v3`), reveal commitments and settlement quanta separately. Imported terminal arithmetic is not production settlement authority.

Completion states at handoff:

- Capture: partial; three ordinary mixed rounds complete, including independently observed8× Banker win. Other required branches remain ledger-open.
- Specification: evidence-linked core complete; full-game requirements still partial.
- Terminal: playable captured core; nine focused tests pass. Shared-host Cargo/PTY validation is a separate root handoff state.
- Engine integration: deferred, not started.
