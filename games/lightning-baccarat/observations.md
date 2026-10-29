# Lightning Baccarat observations

Observed 2026-10-12 in the authorized official free-play demo. These observations belong only to `lightning-baccarat.usd-commission-A`. Standard Baccarat coverage is not inherited. Raw session URLs, traffic and proprietary scripts stay under ignored `research/evidence/lightning-baccarat/`; [evidence-index.json](evidence-index.json) publishes hashes and sanitized provenance.

The official entry page launches a separate `/mobile-game/` window, then a cross-origin showcase wrapper and nested same-origin application iframe. The initial capture incorrectly waited for the public page's hidden iframe and failed; `discovery-v2/failure.json` preserves that failure. `discovery-v3` corrected the popup journey, recorded initial game state, and retained 22 unique loaded CDN script bodies. The actual Lightning application is `rngbaccara.lightning.8e52a51b.js`, SHA256 `b59d235ba964139672159e2435fa9c20feed54156b999283870fba37f74b1cbb` (865,976 bytes). Capturing or analysing a payout module alone is not discovery closure.

Installed REA 6.2 schemas/help and executed REA inspection/screenshot evidence are separately retained in `environment/` and `rea-discovery/`. Source documentation remains 6.4.0 at `bb266226707135ad9f181e6c3afd6af0ef62fb22`; no newer flags are assumed. REA scenario actions do not include canvas coordinates. The companion driver dispatches native mouse events with live canvas bounds and iframe offsets, logs each intended target, and waits for per-bet accounting changes. Read-only DOM evaluation traverses the same-origin nested application document; it does not mutate the game or accelerate its clock.

## Ordinary gameplay witnesses

| Witness | Initial → debit → settlement | Fresh result | Independent significance |
| --- | --- | --- | --- |
| `mixed-v1` | $1,000 → $994 → $995.95 | Shoe round22→23; Player T♥ J♦ =0, Banker7♠ A♥ =8, natural | All five enabled targets placed individually; each$1 incurs$.20 fee. Banker returns$1.95; other four wagers lose. |
| `mixed-followups-v1`, first | $995.95 → $989.95 → $998.90 | Round23→24; Player4♦ Q♣ 7♥ =1, BankerK♣ 4♥ 8♦ =2 | Selected K♣8× matches Banker; returned$8.95 proves$8 multiplied profit plus$.95 returned original stake. |
| `mixed-followups-v1`, second | $998.90 → $992.90 → $994.85 | Round24→25; PlayerA♠ Q♠ =1, BankerA♣7♦ =8, natural | Lightning A♠3× andQ♠4× match the losing Player hand; Banker still returns ordinary$1.95. |

The roster is Player, Banker, Tie, Player Pair and Banker Pair. The passive `PlayGame` request and per-click `CLIENT_BET_CHIP` messages corroborate every intended target, not just total-bet changes. Generic result payloads also name disabled Small/Big/Bonus wagers; these strings do not add enabled bets to this variant.

After the first round, ordinary REBET debits the entire$6 book ($995.95→$989.95), and one undo refunds it to$995.95 with active wagers0. The passive new-game identity, game-count increase, accepted original book, result/payouts, visible restored REBET control and balance are linked in the capture, so previous result text is not used as readiness. Semantic fixtures contain no session tokens or original art.

`mixed-v1` has520 timestamped frames over29.806seconds; the followup recording contains two complete normal-motion rounds. Selected Lightning cards become public before hand faces; the table camera moves for dealing; Player reveals precede Banker; third-card reveals follow initial cards. Illustrative exact frames: `mixed-v1/frames/00280.jpg` at+5.097seconds shows selected8♦4×/7♥2× with first backs; `mixed-followups-v1/frames/00085.jpg` at+8.041seconds shows the selected four Lightning identities and only the first Player face. Full recording indexes preserve intermediate frames and timestamps. The baseline used `no-preference`, allowed service workers, passive Network/screencast and read-only DOM snapshots, without V8 coverage, response replacement or timer overrides. Chromium151 headless uses SwiftShader; wall timing is not assumed identical to production hardware.

## In-game help and static inference

`help-loaded/before.json` is an official-description observation, separate from ordinary settlement witnesses and from tutorial gameplay. It documents 20% added to every placed bet; virtual52-card selection of1–5 Lightning cards; multipliers2/3/4/5/8; compound products; fees retained on Player/Banker Tie pushes; Pair first-two matching; Pair≤20%main after312 dealt cards; eight-deck burn/draw rules; and aggregate profit cap$500,000. These descriptions do not close unobserved ordinary branches.

Exact captured module17605 corroborates product calculation for hand cards, first-two Pair scope, both-hand Tie scope and repeated identity occurrences. Static inference remains partial. Installed REA6.2 full loaded-application analysis executed successfully as `ev_20dc8304d501ade2b4a26f21fec10264b52d700fac9392a7ea56ce51b6185233`:22 files,6,950,920 bytes,2,333 modules,1,766,967 AST nodes,0 parse failures,0 truncated scopes. Its dynamic/unavailable graph dependencies remain incomplete; two self-referential async references were omitted. This inert analysis does not prove execution or server RNG behavior. Complete output is private and approximately1.16GB.

Help displays six chips. Passive ordinary chip messages disclose seven values [$1,$2,$5,$25,$100,$500,$1,000]; the last is unaffordable from initial$1,000 when the fee is included. The native palette uses these independent values with the shared menu grammar. Its affordability checks cover stake plus fee.

## Open branches and declared exceptions

[coverage.json](coverage.json) enumerates150 prioritized cases:56 verified across distinctly labelled normal-demo, official-description and static-inference observations;94 remain open. Ordinary Player wins, Tie wins/pushes, Pair wins, multiple winning strikes, rare cap allocation, capped chip increments, late-shoe restriction changes, free-hand batching, complete roads/probes, shuffle/manual cut/skip, settings/history, tutorial, recovery and additional configurations remain open. No inherited variant closure or RNG distribution claim is made.

The native slice uses a compressed6200ms reveal timeline, uniform local Lightning selection probabilities, a chronological history model, one free hand per command and automatic new local shoes at exhaustion. These are terminal adaptations, not captured Evolution behavior. Full roads, interactive shuffle/cut, free-hand batch threshold, settings/history panels and clipped limit increments are omitted. Unknown mixed-win cap allocation is refused without settling or mutating funds.

Focused native assertion links are now recorded in [capture-linked-tests](validation/capture-linked-tests.md) and the ledger. 39 cases are marked `verified-capture-linked` with explicit named tests, ordinary fixture hashes and bounded assertion scopes. Capture closure is unchanged; unasserted per-leg outcomes, help/static/synthetic branches and complete motion parity are not promoted. Candidate digest binding remains deferred to the root validation index.
