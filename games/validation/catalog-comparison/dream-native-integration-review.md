# Dream Catcher numbered receipt integration review

The three new ordinary fixtures fit the current `CaptureFixture` serialization and unmultiplied settlement calculation. They are suitable for exact native replay tests after root integration. This is an **offline source/receipt review**, with no browser, Cargo, executable, source, owning-ledger, or Git action. It does not admit a native candidate or close AUD-013.

The [capture supplement](dream-multiplier-followup.json) is the ordinary authority: eight genuine single-number rounds, six $0.10 wagers per round, 48 individually checked debits, actual six-row requests/payouts, final balances and restored betting. Source module SHA256 is `08834c2480e23efa7ea63d01bbc42fbd679233cf30213b4828d14e5a599092d6`. GameSetup lacked a release version; older ledger version labels must not be inherited. Initial seeded 2X history is excluded.

## Fixture and receipt reconciliation

Each fixture has exactly One/Two/Five/Ten/Twenty/Forty, each ten cents, and exactly one `Sector::Number` in `round.spins`. Its schema version, game ID, ordinary observation mode and evidence links match [capture.rs](../../../src/dream_catcher/capture.rs:10). No new multiplier/cap interpretation is encoded.

| Fixture in private capture directory | Actual cycle | Initial cents | After placement | Gross cents | Final cents | Net cents | Request / result indices |
|---|---|---:|---:|---:|---:|---:|---|
| `ordinary-all-six-number1-cycle1.json` | cycle-1 | 100000 | 99940 | 20 | 99960 | −40 | 48 / 52 |
| `ordinary-all-six-number20-cycle7.json` | cycle-7 | 99770 | 99710 | 210 | 99920 | 150 | 238 / 242 |
| `ordinary-all-six-number5-cycle8.json` | cycle-8 | 99920 | 99860 | 60 | 99920 | 0 | 265 / 269 |

The requests contain the complete six-target book. Each payout contains one winning row with gross `(number+1)×10` cents and five losing rows with zero gross. Losing-row net is −10 cents each. The Twenty winner is +200 cents on its own wager, but **whole-book** net is +150 cents; Five is +50 cents on its wager, but whole-book net is zero. Avoid confusing a winning tile with the player's aggregate round performance.

Actual numbered credits are independently confirmed by `balanceUpdated` receipt pairs: cycle1 events50/51 (99940/99960); cycle7 events240/241 (99710/99920); cycle8 events267/268 (99860/99920). The GameResult balance is the **pre-credit** balance. Credited traffic can precede the public wheel stop; the native reveal uses its public-state gate, never the receipt's arrival as a visual reveal.

Fixture SHA256 identities:

- One: `23a70c60b50975e7ba2d863134d9c94cb6113acbfe35e3455adaabb064c405e0`
- Twenty: `a28d84ff0f920d033e130f3ef53c25044a39d4ff1a0ba843f7f5ae07df1498d3`
- Five: `fe69e3fa2b6f39260a6b493bf5b3515121df3c5713bd5847264ebc4bc8065cc7`

Their complete files are under `research/evidence/catalog-comparison/dream-multiplier/`. This review checked exact receipt-derived arithmetic and field values against source; it did **not** call `CaptureFixture::validate()` or run a Rust test. [rules.rs:105](../../../src/dream_catcher/rules.rs:105) agrees statically for these uncapped, unmultiplied outcomes. Root should integrate the bytes unchanged, then execute validation.

## Exact keyboard process proposal

Run each integrated fixture with `target/debug/evolution-terminal --replay <owning fixture path> --theme casino`. `--game` is unnecessary because `main.rs:125` selects Dream Catcher from the explicit fixture game ID. Use separately owned `XDG_CONFIG_HOME`, existing process capture limits, and both **64×22** and **132×40**. Freeze/hash the built candidate after root finishes its current source increment. No current binary identity is claimed here.

The shared menu accepts `10`, `20`, `40` as multi-character mnemonics: the first digit highlights its exact or prefix match, and the next digit completes it. **Only Enter debits.** Chip menu `i → 1 → Enter` chooses $0.10 without debiting. A number outside a bet popup chooses a chip preset; it does not mean a bet target. The existing compact ordinary process puts all placements in one write, which proves the book but does not show the intermediate no-debit highlight states. Stagger the new journey:

| Process time ms | Exact input bytes (JSON string) | Expected action |
|---:|---|---|
| 100 | `"i1\r"` | Select $0.10 chip, no debit |
| 250 | `"b1"` | Highlight One, no debit |
| 350 | `"\r"` | One wager, total10 cents |
| 450 | `"b2"` | Highlight Two, total stays10 |
| 550 | `"\r"` | Two wager, total20 |
| 650 | `"b5"` | Highlight Five, total stays20 |
| 750 | `"\r"` | Five wager, total30 |
| 850 | `"b10"` | Highlight Ten, total stays30 |
| 950 | `"\r"` | Ten wager, total40 |
| 1050 | `"b20"` | Highlight Twenty, total stays40 |
| 1150 | `"\r"` | Twenty wager, total50 |
| 1250 | `"b40"` | Highlight Forty, total stays50 |
| 1350 | `"\r"` | Forty wager, total60 |
| 1700 | `" "` | Commit original book and start one captured spin |
| 2050 | `"b1\riuadrx"` | Local native edit-lock probes; no Space and no debit |
| 5500 | `"r"` | Local native full-book rebet (not source evidence) |
| 6000 | `"u"` | Local native undo restores exact settled balance |
| 6500 | `"q"` | Exit normally |

Individual native placements must show the correct cell chip and exact ten-cent stake, not merely an aggregate balance. The six input-confirmation deltas should be asserted against the fixture's **actual starting balance**, not hardcoded $1,000; Twenty and Five start at different balances. Test the exact six-entry book before spin. Do not use `a` as the primary journey: it bypasses the requested contextual bet-menu grammar, though a separate atomic-all local test remains useful.

## Public gates and settlement windows

Current [app.rs](../../../src/dream_catcher/app.rs:83) exposes a number at elapsed2300ms, applies numbered credit at2800ms, and finishes/restores app controls at3400ms. Space1700ms therefore gives **expected nominal** process boundaries4000/4500/5100ms. These are native compressed pacing, a deliberate terminal adaptation; ordinary browser frames had much longer variable duration and do not establish these exact milliseconds. Scheduler/frame timing must be observed in the actual candidate, with exact tick tests proving the thresholds and process checks using windows away from their edges.

| Suggested process window ms | Required public evidence |
|---|---|
| 1450–1650 | Original after-place balance, On table $0.60, six correct-region chips; CAPTURE REPLAY label |
| 1850–2150 | WAGERS LOCKED, original after-place balance, hidden central result, empty public outcome trail |
| 2500–3800 | WHEEL IN MOTION; **no** actual result/settlement/history credit; $0.60 stays committed |
| 4100–4380 | NUMBER REVEALED; exact winning number public; balance still after-place; results not credited |
| 4650–4950 | SETTLED · RESTORING CONTROLS; exact final balance, RETURNED and NET; six settlement rows in model |
| 5250–5420 | BETTING READY; exact final balance/gross/net; no second settlement |
| 5650–5850 | Local rebet: final balance−60 cents and On table $0.60 |
| 6150–6350 | Local undo: exact final balance and On table $0.00 |

At **64×22**, the wheel inner region has five rows, so the separate `PUBLIC n` trail line is omitted. Assert the central `[ n ]` result and status there; do not require a wide-only PUBLIC line in the compact process. At **132×40**, require `PUBLIC 1`, `PUBLIC 20`, or `PUBLIC 5` as appropriate. The decorative scrolling strip contains many numbers before reveal; an assertion that the winner's digit appears nowhere would be invalid. Assert the central unknown result, `public_sector()==None`, empty public trail and absence of final result/history/credit before the gate.

Use final receipt assertions for each fixture: One `Balance $999.60`, `RETURNED $0.20`, `NET -$0.40`; Twenty `Balance $999.20`, `RETURNED $2.10`, `NET $1.50`; Five `Balance $999.20`, `RETURNED $0.60`, `NET $0.00`. The reviewed `presentation::money` puts a negative sign before the dollar symbol; this is a native formatting detail, not source evidence. The final local rebet balances are respectively 99900, 99860, 99860 cents; undo restores 99960, 99920, 99920.

The idle/default captured native fixture is already $0.10, but explicitly exercising `i1\r` prevents a shortcut from being mistaken for a denomination test. Avoid further Space during baseline animation: it invokes quick reveal, or finishes the current numbered settlement, changing the timing journey. Reduced motion is a **separate adapted test**: it immediately finishes on start and has no pre-credit animation interval. It must preserve the same six-row settlement and exactly-once credit.

## Exact unit/render verification proposal

Add one named, parameterized ordinary test across all three fixtures, both terminal sizes and normal/reduced modes. It should execute the same keyboard journey through `handle_key` rather than direct `place()` calls, assert every highlight is financially inert and every Enter targets the intended cell, and render the real Ratatui buffer at each relevant boundary. Native lock probes are synthetic/local verification of the current app; the source capture did not attempt those invalid edits.

For normal mode, advance exact elapsed totals2299→2300→2799→2800→3399→3400ms. Before2300, `public_spins` is empty, `public_multiplier()==1`, balance remains after-place, results/history empty. At2300, only the captured number is public, with no credit. At2800, exact six result rows and totals exist; table stakes have cleared and `table.locked` is false, while `App::busy()` remains true, so **app edits still must be rejected**. At3400, app controls restore. A repeated tick/finish must not credit again or add history. Test exact fixture bet/net rows, not just totals.

Test single-use replay separately: after the local rebet, another Space must say `Capture replay complete`, keep the restored book/balance, and start no RNG round. Beware Space with an empty book calls native rebet **before** the single-use guard; it is not a second captured spin. This behavior is local/native only. Wrong or incomplete book should be refused without starting a spin. Main's `--snapshot --scene deal` currently places only One; it cannot represent these six-wager replay books and will refuse the original-book gate. Use keyboard process capture or direct test rendering after the verified keyboard journey instead.

## Findings and unsupported assumptions

- **P1 spatial winning receipt gap:** [ui.rs:192](../../../src/dream_catcher/ui.rs:192) draws only current stake chips. [rules.rs:264](../../../src/dream_catcher/rules.rs:264) empties all stakes at credit, leaving every board cell `○ $0.00`; it does not render the winning-region payout chip or mark that region. The ordinary Twenty [settled frame](../../../research/evidence/catalog-comparison/dream-multiplier/session-1/cycle-7-settled.png) visibly anchors the payout chip on Twenty, with beams/coins and the large wheel20. Current native totals can be correct while this presentation requirement remains unimplemented. Preserve a gap/adaptation entry, or implement a result-row-based spatial receipt and test that the gross return appears on the correct target after credit. Do not count an empty board plus aggregate RETURNED as full visual parity.
- **Existing test scope:** `tests/dream_catcher.rs` has nine test definitions at this snapshot. Its ordinary test at46 validates only the old Number2 fixture and calls `finish()` directly. It does not establish these three new keyboard/reveal journeys. Its menu test at190 covers one Forty wager; its continuation tests at109/141 are explicitly synthetic and cannot close AUD-013.
- **Provisional authority remains:** all fresh outcomes in the new capture are a single numbered sector. No observed 2X/7X, retained-stake continuation, manual/automatic continuation, chained odds, cap limit, Number10/40 win, probability/RNG implementation, speed variant, autoplay, reconnect or source rebet/undo may be inferred from these fixtures. Synthetic tests may remain regression checks with their source class explicit.
- **Appearance/timing limits:** terminal wheel strip and TachyonFX fades are deliberate translations. No executable/frame comparison ran in this review, so compact clipping, theme contrast, winning-region impact quality, continuous animation crispness and process gate fidelity are pending native validation.
- **Evidence classes:** receipt-derived fixture arithmetic is ordinary source evidence; source/model agreement here is static inference; keyboard probes/rebet/undo/single-use checks are proposed local tests; reduced-motion behavior is deliberate adaptation; multiplier continuation remains unresolved capture. No EDGE/PaperRNG/onchain authority is established.

## Reviewed source custody

These identities bind the reviewed files, rather than claiming a complete candidate SHA while root is writing other source. A later app/UI/test edit requires a narrow re-read of the affected conclusions.

| File | SHA256 |
|---|---|
| `src/dream_catcher/capture.rs` | `733850621d0aebae9c7545fffbf02b675e3667dbb6510b6af6d5d5fce2dedd92` |
| `src/dream_catcher/rules.rs` | `a2fb2845d9c22d9f08ff1b2c6bd44293ad83f6bcc1579e7a5e388bbc7bbe8766` |
| `src/dream_catcher/app.rs` | `d3d8ef6eef2bee316cf06af30b57b93c7b7f34af09d1ab8fd775e5e7d9796a58` |
| `src/dream_catcher/ui.rs` | `38fa1e665d2703562b919b9e0eeb44b11bae0a7d06218de4bfed73cb191e1e90` |
| `tests/dream_catcher.rs` | `f909b5ac16632ee60ca7ed369a8b0278e532230ee2d151c70a94e799ae21b8a4` |
| `src/navigation.rs` | `e0958af43103a5c8c4aae875e7d53024dd2ce7324e2e1be606f3ad5a10ef6ec0` |
| `src/main.rs` | `57cde2cfb22d67bd5cc96c6fb759770c67ec5543226e2f88094a8361a7c88c00` |
| `dream-multiplier-followup.json` | `e67aebff1365bb46979fe59ade2723a1881f4fcec382036a09e100985829b8a8` |

Completion: ordinary numbered evidence and the integration plan are ready; native execution/admission is pending; AUD-013 remains open; economics/engine integration remains deferred. The auditor wrote only this review during the offline slice.
