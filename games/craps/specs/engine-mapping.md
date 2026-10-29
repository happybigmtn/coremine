# PaperRNG authority and presentation mapping

Stage two is **not integrated**. PaperRNG was inspected read-only at `a085ed3e1a5a49bbd4231654284e9568b4dad0c1` with a clean working tree. [Machine-readable mapping](engine-mapping.json) records all 40 canonical wagers, all 28 Evolution base targets, 24 attached-odds targets, every inventoried betting control and exact source hashes. This inventory is not a parity certificate.

| Evolution / terminal feature | PaperRNG mapping | Acceptance before enabling |
| --- | --- | --- |
| Pass, Don't Pass, Come, Don't Come, Field, four Hardways | Same-family candidates | Compare each phase, own-point transition, payout, persistence and terminal Run refund; no exact-match claim yet |
| Win/Lose 4/5/6/8/9/10 | Yes/No numbered races, translated semantics | Engine ratios, legality, stake quantum and settlement replace demo values; working/off policy requires a separate design |
| 2/3/7/11/12 next-roll propositions | Corresponding Next totals, translated semantics | Use canonical economics and stake quantum, not the displayed Evolution ratios |
| Any Craps, combined C·E | Unsupported canonical aggregate | Keep unavailable unless a separately specified engine feature exists; decomposition has different economics |
| Four parents × six attached-odds points | Unsupported canonical attached odds | Do not implement production odds inside the renderer or attach them to arbitrary engine legs |
| Next 4/5/6/8/9/10, Yes/No 2/3/11/12 | Added PaperRNG features | Render each independent target using canonical board descriptors; no inherited Evolution coverage |
| Undo, double, clear, repeat | Draft actions before commitment; Run restrictions afterward | Validate canonical permitted actions; atomic draft validation; prevent edits after Run commitment |
| Shoot, skip, speeds | Presentation of ordered disclosures | Effects never generate outcomes, advance unavailable disclosures or change settlement |
| Off/keep-winner controls | Unmapped authority behavior | Require an explicit canonical action/policy; local toggles cannot mutate production state |

PaperRNG's schema exports the authoritative wager definitions, phase admission and stake quantum. Its board and display modules define regions, names, point/outcome/trace semantics. The current terminal reference uses engine presentation and ordered receipt replay; it is not a pre-existing Ratatui/TachyonFX application.

The freely editable demo's throw loop differs from a finite committed Run. Build a draft, validate and commit through the authority boundary, then render only ordered authenticated disclosures. Distinguish provisional intermediate wins, final settlement, unresolved/refunded stakes, wallet funds, available credits and outstanding debt. An animation or client counter cannot turn a provisional payout into spendable funds.

The current shared `TerminalGame` shell owns lifecycle and input transport. The current `TableView` is intentionally an Evolution-shaped stage-one snapshot and imports the local bet type; it is not the completed multi-engine adapter. Stage two must introduce canonical adapter actions and typed public events without calling `demo.rs` for randomness or settlement. Game-specific contracts stay outside the shared shell. Card decisions, continuation spins and multi-card portfolios will require their own typed adapters.

Required comparison fixtures: every canonical wager/phase and quantum, every own-point transition, finite Run stop/refund, mixed outcomes, receipt identity/order/authentication, provisional/final accounting and wallet/credit/debt labels. Use PaperRNG's owning tests/fixtures for canonical expectations. The local simulator's tests cannot certify these obligations.
