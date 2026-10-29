# Dream Catcher ordinary multiplier followup

AUD-013 remains open. The bounded attempt completed eight ordinary numbered rounds with all six bets accepted and fully reconciled, but no fresh 2X/7X. Capture completion for these numbered rounds does not establish multiplier continuation, terminal parity, or engine integration.

One fresh owned profile on CDP 9356 ran for 372.570 seconds (6.21 minutes), then stopped at the eight-wheel-stop limit and closed. Outcomes were **1, 1, 1, 2, 1, 1, 20, 5**. Each round placed $0.10 on 1/2/5/10/20/40. All 48 individual debits were checked against cumulative total and actual DOM target; eight distinct fresh receipts independently contained the exact six-target book and six payout rows. Betting readiness and an enabled visible REBET returned after each settlement.

| Cycle | Number | Initial | After debit | Gross return | Final | Net | Play / result indices |
|---|---:|---:|---:|---:|---:|---:|---|
| cycle-1 | 1 | $1000.00 | $999.40 | $0.20 | $999.60 | $-0.40 | 48 / 52 |
| cycle-2 | 1 | $999.60 | $999.00 | $0.20 | $999.20 | $-0.40 | 84 / 87 |
| cycle-3 | 1 | $999.20 | $998.60 | $0.20 | $998.80 | $-0.40 | 117 / 121 |
| cycle-4 | 2 | $998.80 | $998.20 | $0.30 | $998.50 | $-0.30 | 147 / 151 |
| cycle-5 | 1 | $998.50 | $997.90 | $0.20 | $998.10 | $-0.40 | 180 / 184 |
| cycle-6 | 1 | $998.10 | $997.50 | $0.20 | $997.70 | $-0.40 | 212 / 216 |
| cycle-7 | 20 | $997.70 | $997.10 | $2.10 | $999.20 | $1.50 | 238 / 242 |
| cycle-8 | 5 | $999.20 | $998.60 | $0.60 | $999.20 | $0.00 | 265 / 269 |

Total stake **$4.80**, gross return **$4.00**, net **−$0.80**, final balance **$999.20**. Money above uses integer cents from actual receipts; binary floating point diagnostics in the preserved raw driver are not silently treated as monetary discrepancies.

Actual iframe origin `https://showcase.evo-games.com`, path `/frontend/evo/r2/`, USD/en. The independently captured game module is [`rngmoneywh.horizon.fcc78992.js`](https://static.egcdn.com/frontend/evo/r2/js/rngmoneywh.horizon.fcc78992.js), 659176 bytes, SHA256 `08834c2480e23efa7ea63d01bbc42fbd679233cf30213b4828d14e5a599092d6`. GameSetup has no version field: the prior ledger release label is not inherited. Full passive [source manifest](../../../research/evidence/catalog-comparison/dream-multiplier/session-1/sources.json) retains 21 response entries, with zero dropped collection events.

Installed REA **6.2.0** and newer source documentation **6.4.0** were checked separately. Retained installed browserScenario schema SHA256 is `be4a8e65cc843bcb0f936c0c1ee748d73c71726328f3157d3f341193c8439966`. A companion browser performed native clicks through exact scene DOM targets; per-target rectangles were reacquired each time. State-based balance/total/result/betting predicates replace settlement waits. Outer viewport 1280×900, actual game iframe 742×418, DPR2. Reduced motion was off, speed Normal, service workers allowed, no outcome/timing patch or quick-spin action.

[Continuous normal-motion recording](../../../research/evidence/catalog-comparison/dream-multiplier/session-1/recording.json) retains **543 independently hash-verified frames**, 277 traffic events and timestamped public state samples. Median frame gap was 0.558 seconds; maximum 3.105 seconds. This provides motion chronology, not constant-FPS or crispness admission. Private result and credited-balance traffic often precede the public wheel stop; a terminal replay must gate its reveal and balance display on the public journey. [Cycle7 settled frame](../../../research/evidence/catalog-comparison/dream-multiplier/session-1/cycle-7-settled.png) shows the 20 impact, coins/light beams, winning-region payout chip, LAST WIN $2.10 and balance $999.20.

The new evidence supports **four previously open numbered outcome cases**: `dream-catcher.number1.win.normal-demo`, `dream-catcher.number2.loss.normal-demo`, `dream-catcher.number5.win.normal-demo`, and `dream-catcher.number20.win.normal-demo` under `REQ.DREAM.BET`/`REQ.DREAM.SETTLE`. Repeated One rounds are repeated witnesses, not additional distinct coverage. Owning ledger changes and exact native admission remain the root integrator’s work. Source/configuration identity must accompany any new binding; absent release version stays absent.

Three integration-ready receipt-derived fixtures for One, Twenty and Five are listed with exact hashes in the [structured report](dream-multiplier-followup.json). They match the inspected `src/dream_catcher/capture.rs` schema and reconcile by integer arithmetic. The unmultiplied calculation in `src/dream_catcher/rules.rs:105` agrees statically. The auditor has not executed native replay, keyboard tests, Cargo, or an admission campaign for these fixtures.

`REQ.DREAM.CONTINUATION`, all 2X/7X continuation/retention/no-extra-debit cases and AUD-013 remain **unresolved capture**. A 2X in the initial preloaded history is excluded. No manual or automatic bonus continuation was exercised. Number10/40 winning settlements, chains, cap basis, alternate speeds, autoplay, reconnect and advanced controls remain open. Visible enabled Rebet is a restored-control witness only; it does not establish actual rebet or undo semantics.

A read-only auxiliary inspector used an incorrect frame filter excluding `iframe.html` and failed before issuing any gameplay input. The [diagnostic](../../../research/evidence/catalog-comparison/dream-multiplier/session-1/read-only-diagnostic-failure.json) is preserved separately. The primary driver completed all eight rounds. No synthetic multiplier, tutorial observation, or static inference is counted as ordinary continuation evidence.

Completion states: **capture** — numbered rounds complete, multiplier slice unresolved; **specification** — evidence supplement ready, owning pack unchanged; **terminal validation** — new fixture replay and keyboard journeys pending; **engine integration** — PaperRNG/EDGE/onchain deferred. The next useful native step is the exact One/Five/Twenty fixtures and mixed-book keyboard tests. The next useful capture is a separately bounded real multiplier-to-number cycle; this attempt stops here.

Private [artifact manifest](../../../research/evidence/catalog-comparison/dream-multiplier/artifact-manifest.json) SHA256 `90b8af4404d4a9446f2cdad4f37b67cee598ec700012fbe52e1495397620e006` binds 749 artifacts. Reports contain sanitized amounts, source hashes and private receipt indices, with no account/session identifiers. No source/Cargo/Git or existing owning ledger was edited.
