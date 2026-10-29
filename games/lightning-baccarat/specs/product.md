# Lightning Baccarat reference slice

The enabled USD Commission A game accepts a mixed book of five targets. Each selected chip adds principal plus20% fee immediately; acceptance commits the exact principal book. A fresh round selects public Lightning identities/multipliers first, deals initial Player/Banker cards, reveals the hands in order and applies Baccarat third-card rules. Settlement credits returned principal and multiplied profit once, clears wagers, records a new history result and restores betting/rebet controls.

Requirements bind to this variant's [coverage ledger](../coverage.json), [observations](../observations.md), [evidence index](../evidence-index.json) and [semantic fixtures](../fixtures/). No standard-Baccarat pay table or bet roster is borrowed as variant evidence.

| Requirement | Evidence | Native implementation / verifier | Remaining question |
| --- | --- | --- | --- |
| `LB.*.place`, `stake-fee-debit` | `mixed-v1` all five per-target snapshots + passive intended targets | `rules::Table::place`, `app::place`; captured replay verifies each$1+$.20 debit | Capped increments and custom stake quanta |
| `LB.*.accepted-fresh-round` | Fresh rounds22→23→24→25; accepted request/book; new-game identities | `App::start_deal` locks one immutable pending round | Retries/disconnections and externally advanced rounds |
| `LB.banker.win-standard` | Natural Banker8, return$1.95 | `settle_book`; ordinary fixture replay | Banker losses remain unobserved in this bounded campaign |
| `LB.banker.win-lightning` | K♣8×, return$8.95 | Profitmultiplier plus95%returned principal; exact captured test | Multiple matched cards and duplicated shoe identities |
| `LB.player/tie/player_pair/banker_pair.loss` | Three mixed books, all non-Banker wagers lose | All-five settlements/accounting fixture replay | Ordinary wins and Tie refund variants |
| `LB.rules.fee-all-targets` | In-game help plus per-target ordinary debit | Separate principal/fee/active/net display | Malfunction refund policy |
| `LB.rules.pair-first-two`, `selected-virtual-deck` | In-game help + exact loaded module17605 | Typed `Round::multiplier`; synthetic Pair/Tie product tests | Rare ordinary Pair/Tie compound payouts |
| `LB.*.repeat`, `undo`, `restored-controls` | Ordinary rebet$6/undo$6 and readiness control | Atomic typed books; normal and reduced motion test | Repeat at changed late-shoe limits and maximum clipping |
| Public ordered reveal and camera transition | Continuous timestamped baseline frames | `public_lightning`, `public_card`, `dealt`, `public_result`; fixed card slots and tests | Exact timing parity and all variant animations |

Principal limits from the exposed table are$1–$2,000 Player/Banker,$1–$250 Tie and$1–$500 Pair. Player pays1×compound profit; Banker pays1×compound profit plus95%original principal; Tie pays5×compound profit; Pair pays9×first-two compound profit. A main Tie push returns principal and retains fees. The ordinary8× Banker witness establishes the commission's placement in this formula. General Tie/Pair formulas are supported by description/static evidence and synthetic tests, with ordinary closure open.

Evolution's allocation of the documented$500,000 aggregate profit cap among simultaneous wins is unobserved. The local client applies an AUTHORED pro-rata split of capped profit (largest-remainder cents) and draws selections from the AUTHORED `lightning-baccarat/authored-v3` model; see [ECONOMY.md §4 Lightning Baccarat](../../../docs/ECONOMY.md#lightning-baccarat). The reference client has no real monetary, wallet or chain authority.
