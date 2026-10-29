# Terminal translation and validation

Use the shared shell, navigation menu, palette, amount formatter, original card tiles and TachyonFX. Wager eligibility, fee policy, Lightning selection/matching, payout formula and book transitions stay typed inside `src/lightning_baccarat`. Normal-demo capture evidence is independent of local tests.

| Captured interaction/state/effect | Terminal equivalent | Owner | Validation / qualification |
| --- | --- | --- | --- |
| Click chips, then canvas target | `i` chip menu or1–7; `b`, mnemonic, Enter adds one chip+fee | App + shared `chip_menu_for_at` | Menus consume Enter, repeated Enter events ignored; five-target mixed keyboard replay |
| Reopen target / add mixed wagers | Reopen`b`; target labels show existing principal | `open_bets`, shared popup | All five recorded targets and stakes verified |
| Undo / remove / double / rebet | `u`, Backspace, `d`, `r`; `x` clears | Typed Table book snapshots | Repeat/undo captured; other operations synthetic and open ordinary cases |
| Cost display | Balance, principal, fee, active including fee, gross returned and net | UI + `fee` | Exact debit/settlement fixtures; no conflation of returned principal with net profit |
| Lightning reveal | Gold strip, each selected public identity and multiplier | `public_lightning` + sweep/fade | Public selection precedes cards; compressed timing is explicit adaptation |
| Dealt backs / sequential faces | Three stable reserved card slots per hand; public-gated original card tiles | `dealt`, `public_card`, shared `card_tile` | Future third-card existence and future faces hidden until legal presentation point |
| Lightning strike match | Public matching face receives gold emphasis | UI + bounded TachyonFX effect | No future cards or result leaked; rare match branches remain ordinary-open |
| Winner / settlement animation | Public winner labels, gold settlement fade, returned/net amounts | `public_result`, `finish` | Winner gated behind actual faces; no duplicate credits on ticks/skip |
| Busy controls | Reject betting/edit/chip commands while pending | App input routing | Enter/Space intentionally skip and settle; other wagering keys locked |
| Reduced motion / resize | Immediate same settlement; clear geometry effects | TerminalGame | Reduced/normal capture equivalence; compact64×22 and wide132×40 tests |
| Suite switch | F1 preserves book/session and pauses local presentation | Shared host | Root host/PTY validation pending at handoff |
| Free hands / roads / shuffle | One`f` free hand; chronological history data; automatic local shoe | App/Table | Batching, full roads and interactive shuffle/cut deliberately incomplete |

`/tmp/edge-lightning-baccarat-tests.rs` is the nine-test handoff draft. External rustc validation against cached dependencies passed all nine named tests before suite integration. This is focused source validation, not packaged terminal parity. Root will wire the module into the shared binary and run serialized Cargo/clippy/PTY checks. No PaperRNG integration is claimed.

6200ms local sequencing compresses the approximately15-second observed ordinary game journey. Fixed public stages retain information order; timing parity remains open. Original graphics replace the perspective camera and strike art. No proprietary assets are copied into the product.

## Per-wager completed results increment

`v` now opens the shared read-only receipt; arrows/Home/End inspect individual wagers and Esc/v closes. Wide layouts separate live NEXT BOOK and LAST COMPLETED; compact layouts retain Last Rn and per-target result summaries. Exact principal, upfront fee, gross return, signed net and saved round/balance are projected from this pack's existing settlement authority. Returns/half returns take precedence over win/loss; matched multipliers on losing wagers are informational. New bets, table changes and shuffle do not relabel an old completion; successful free hands publish an explicit no-wagers receipt. Transaction inputs inside the view cannot mutate the book.

[The bounded implementation mapping](../../validation/catalog-comparison/settlement-display-plan.md), [independent financial oracle/review](../../validation/catalog-comparison/settlement-display-review.md), [actual native keyboard/layout review](../../validation/catalog-comparison/settlement-display-visual-review.md), and [exact candidate index](../../validation/index.json) bind this change. Ordinary browser fixture provenance is preserved; synthetic tie/cap/width/lifecycle checks remain synthetic. Source outcome coverage and full animation timing parity remain open. Economics and engine adaptation remain deferred.


## 2026-10-14 public ceremony and first-play guide checkpoint

This scoped increment supersedes the earlier strip/whole-region-effect mapping for
Lightning Baccarat. It does not close the game's ordinary branch ledger or establish
source timing equivalence. Candidate compilation, packaged captures and independent
visual review are pending the coordinator's shared queue.

The dominant object is the selected rank/suit card above the two hand regions. The
player questions are: **placement**, what does each target cost; **anticipation**,
which identities were selected for this round; **reveal**, did this exact public
face match and what potential did it create; **settlement**, did that wager win
and what was actually returned after the fee. The guide is an original terminal
design, not an observed source onboarding flow.

### Reference and accounting authority

Reuse the retained normal-demo `mixed-followups-v1` campaign, configuration
`lightning-baccarat.usd-commission-A`, table `rnglbaccarat0001`, frontend
`6.20261012.93456.66318-20b8384611-r2`, server
`14.20260907.160426-98c165e0`. The actual iframe script
`rngbaccara.lightning.8e52a51b.js` has SHA-256
`b59d235ba964139672159e2435fa9c20feed54156b999283870fba37f74b1cbb`.
Original REA 6.2 captures remain untouched; no new browser observation is claimed.
Native verification will use the verified REA 6.5 package and an immutable shared
candidate supplied by the coordinator.

The worked winning book is `mixed-banker-boost-eight`: five $1 principals plus
five $0.20 fees debit $6, wallet $995.95 → $989.95. K♣ at 8× matches Banker;
Banker wins, returning $8 profit plus $0.95 principal = $8.95. Its leg nets
+$7.75; the whole book nets +$2.95, wallet $998.90. The separate
`mixed-banker-losing-lightning` receipt has Player A♠3× × Q♠4× = 12× potential,
but Player loses and returns $0. Unmatched Banker returns $1.95, whole-book net
−$4.05. Examples carry no live data, debit, shuffle, settlement or game-clock
advance. The guide can be skipped with Esc and replayed with `?`; `e` opens
bounded source/evidence notes. Capture replay starts at the table and exposes the
guide explicitly through `?`.

### Measured storyboard, first source checkpoint

Clock origin below is the retained recording's first CDP screencast timestamp
`1791845785.604847`. These are recorder offsets, not accepted-action latency.
Accepted client action/server clocks have not yet been aligned; leave that
measurement open. Frame bounds below are deliberately broad witnessed bounds,
not an invented exact event time. The retained reference has variable-rate gaps;
its selection interval cannot certify a 200ms strike path or smoothness.

| Scene / stable identity | Source witnessed bounds and spatial role | Native mapping / input and disclosure | Verification / disposition |
| --- | --- | --- | --- |
| `lb.place.full-book` · Player/Banker/Tie/P Pair/B Pair | `deal-one` and frame45, recorder+3.285s: $989.95 balance/$6 total; chips on table targets | Existing b/mnemonic/Enter books every target with per-bet 20% fee; guide shows $1+$0.20 and full-book $6 | Exact fixture/debit tests retained; placement board shape is inherited and not redesigned here |
| `lb.commit.lock` · round24 | Frame60 +4.210s: fresh deal and concealed selection; source acceptance clock alignment open | Space locks live controls, replay pending; no selected face or hand/result disclosed yet | Existing shared authority; packaged check pending |
| `lb.selection.arrive` · 8♣3×, K♣8×, 6♥3×, A♣3× | Frame60 +4.210s has no readable selected row; frame65 +5.641s has first identities; frame70 +7.152s has all four above hands | Five capacity slots, each public identity turns neutral back→edge→face over320ms; unused capacity becomes — after selection ends. These turn graphics are a terminal adaptation | Source order/endpoints observed. Exact source path and flip mechanism unclaimed; native intermediate frames pending |
| `lb.hand.first-face` · Player4♦ | Frame80 +9.838s shows backs; frame85 +11.063s shows Player4♦ at left hand, other initial backs | Existing shared public-card schedule and stable slots; selected rack remains above hands | Source ordering observed; exact native semantic-frame comparison pending |
| `lb.match.banker-kclubs` · selected slot1 → Banker | Frame110 +12.352s shows Player4♦Q♣, Banker concealed; frame112 +12.845584s has raised Banker back/dark K♣ selection; frame113 +13.344233s has Banker K♣ face/8× and bright selected K♣ electrical outline; decisive gap498.649ms | First public rank+suit match triggers420ms localized travelling zigzag from rack slot center to Banker anchor; persistent B MATCH/8× potential survives cue. Does not imply payment | Source selected-card/hand relationship observed; terminal path,420ms and highlight art are original adaptations |
| `lb.result.banker` · all five wagers | `settled-one` records Banker win/$8.95 return; exact reveal/credit frame brackets still open | Only public result changes B MATCH→B WIN; inherited receipt retains all five principal/fee/gross/net rows, wallet998.90 | Exact fixture accounting asserted; separate win movement/loss collection animation remains open |
| `lb.result.losing-match` · Player12× | `settled-two` and separate losing-match receipt: Player match loses, Banker wins | P MATCH→P LOST and zero Player return; potential never labels a pending payment | Independent receipt test; packaged contrast scene pending |
| `lb.ready` · completed book/repeat/undo | Followup repeat/undo source receipts | Existing repeat/undo restores full book/exact600 debit and600 undo; no consumed cue replays | Focused tests retained; critical resize/redraw acceptance pending |

Source frame SHA-256 values are in the private campaign's `storyboard.json`; the
source contact sheet preserves original file indices and recorder offsets.

### Motion contract

`Ceremony` consumes only public selected cards, public face matches, public result,
round identity and reduced-motion state. It never owns cards, randomness, stake,
fee, outcome choice, credit or disclosure thresholds.

| Cue | Trigger / payload | Anchors, clipping and layer | Clock / end / interruption |
| --- | --- | --- | --- |
| Selected-card arrival | A new public selection index in the current round; rank/suit/multiplier payload already public | Its fixed fifth of the reserved selected-card rack; patterned back, narrow gold edge, expanding face, original graphics. Face ink starts only halfway through local turn | Tick-only320ms: back0–28%, edge28–50%, linear face width50–100%. Finite completion leaves full public card. Redraw cannot age it |
| Hand match strike | New public rank+suit match bit for Player or Banker | Selected slot center horizontally toward corresponding hand center, at rack-bottom row; white zigzag/head then gold endpoint. Clipped to frame; never paints over hand labels or faces. This is an original symbolic path, not source geometry | Tick-only420ms; head reaches anchor160ms, localized hold/restoration. No money action. Each match consumed once per round |
| Reduced motion / skip / catch-up | Reduced flag, settled state, or tick greater than420ms | Full current public cards and labels; no transient cue | Same public endpoint and exact account; skip/settlement cancels; missed cues are consumed without replay |
| Resize / help | Layout changes or `resized`; guide/notes opens | Cancel geometry-bound cues, retain consumed public transitions. Guide displays only inert example graphics | Resize does not reset cue identity. Guide/notes pauses inner game and cue clocks; reopening never spends or settles |

### Acceptance matrix for the shared candidate

All rows are **open** at this source checkpoint. Passing source tests alone does
not promote them. Keep each row's exact binary/scenario/configuration/frame hashes
and effective color environment in the campaign index.

| Required actual process | Evidence still needed |
| --- | --- |
| Normal64×22 | Full five-target placement→debit→selection back/edge/face→Banker match→receipt→ready; inspect actual RGB and critical motion samples |
| Normal132×40 | Same semantic fixture and criteria, with actual positions/negative space and no clipped financial/control copy |
| Reduced64×22 | Same full book/settlement endpoint, useful still selection and matching labels, no cosmetic trajectory |
| Reduced132×40 | Same endpoint and wide persistent state; no borrowed compact or normal evidence |
| Critical resize | Resize during selection turn or match, then continue; no cue replay, leak, duplicate credit or lost book; useful post-resize state |
| Coach/replay | Actual first local entry, all four examples, skip, nonempty-book reopen, notes and pause; explicit replay-fixture guidance access |
| Losing-match contrast | Actual Player12× potential→P LOST/$0 leg, correct full-book receipt |
| Cadence / review | Time-index RGB capture, at least three samples across shortest assessed phase; measured max/median/p95 critical gaps and frame-budget claim; source/native semantic contact sheet and independent review |

Open source branches remain ordinary Player/Tie/Pair wins, multiple winning
strikes, cap allocation, late-shoe clipping and Evolution's unrecovered selection/RNG
probabilities. Local selection uses the AUTHORED `lightning-baccarat/authored-v3`
model; it and the compressed6200ms timing remain explicit adaptations. EDGE/PaperRNG/production integration is deferred.


### First actual132 preview rejection and bounded correction

The exact preview `997a6e8113a7385126abc3389a6fae599a17782ec1eb265652f5f5825cefeedc`
ran one normal132 mixed winning journey through actual REA6.5, with RGB present
in its first product frame at20ms. Wallet998.90/gross8.95/net2.95 were eventually
visible, but this was a preview, not admitted packaged acceptance. The observer
has1980ms and4360ms gaps spanning selection and strike; delayed v/rebet/undo
inputs also break the intended timing. Preserve that attempt in
`parallel-20261014-ceremony/preview-132.capture.json`; all motion/cadence acceptance
rows remain open. The source/predecessor/current contact sheet and personal
review are `preview-before-after-contact.png` / `preview-review.json`.

The personally inspected selection endpoint was rejected:26-column ×5-row faces
joined into a104-cell gold banner. The bounded source correction now uses shared
`CardTurnGeometry` / `CardDetail` in the existing320ms back/edge/face phases.
Minimum portrait width measures complete public copy plus borders, giving a
10-column ×5-row SELECTED object centered in each semantic column, contrasted
dark outlines and real gutters. One footprint drives neutral patterned back,
one-column edge and growing face. Compact copy remains complete outside the
turning sliver after the existing face boundary. A portrait value line appears
only once it fits in full; partial rank/multiplier fragments are omitted. This
correction awaits root compile and a new immutable visual checkpoint. It does
not repair the observer stalls or close any capture row.


### Portrait preview outcome and next spatial board checkpoint

One actual REA6.5 normal132 preview used immutable binary
`67c1d240aa6462aca07b4fc91609f6cdd5b02181851fe2a147dd120aee3a1e5c`.
Its244 frames include actual RGB at210ms and distinct10-column selected portraits.
Personally inspected neutral back3310ms, edge3450ms, opening3500ms, full
identity3600ms/full copy3650ms; the joined-banner rejection is resolved for this
preview. Turn sample gaps max/median/p95 are50/50/50ms; strike gaps60/60/60ms.
The160ms moving strike has three samples but exceeds the strict53.3ms gap target.
Other matrix cells and source path equivalence remain open.

Automated finite checks are19/20: after two retained selector repairs, the receipt
selector still catches an incomplete9560ms PTY draw. Personally inspected the
complete9820ms modal: all five principal/fee/gross/net rows, gross$8.95, net+$2.95,
wallet$998.90. Preserve this automated readiness failure separately from manual
receipt confirmation; neither is broad packaged admission. The private review and
source/predecessor/current contact sheets are `portrait-preview-review.json`,
`portrait-source-before-after-contact.png`, `portrait-turn-intermediates.png` and
`portrait-strike-intermediates.png` under the campaign directory.

The next source checkpoint replaces the inherited flat list with the shared
five-target felt and an independent Lightning `BoardState`. Lightning's own
frame45, SHA256 `e77b5befcff13dd36f81e21204c8cdd7eaed4c7cc287ad76240ca8b8e4f599ed`,
shows Player Pair/Banker Pair above Player/central Tie/Banker, five target chips,
and$6 total/$989.95 wallet. Approximate source chip centers and explicit native
geometry adaptations are retained in `spatial-board-contract.json`. Sharing
geometry transfers no Golden rules, configuration or observed branch coverage.

Original terminal chip carriers acknowledge placement over260ms and show
completed loss collection500ms/return travel650ms. Persistent stake/last-result
labels remain protected. Rendering cannot age cues or change credit; ticks carry
settlement overshoot, skip/finish consumes, and resize/reduced motion cancels.
Guide/notes pauses both game and cosmetic clocks, with a shell pause signal.
These are terminal designs awaiting focused compilation and actual RGB captures.

Red rank/suit ink changes from RGB220/105/92 to118/24/36. Calculated sRGB contrast
on selected gold218/184/113 improves1.78:1→5.75:1, and on matched white235/230/214
from2.71:1→8.73:1. Hearts/diamonds retain red identity; compact copy on the paper
uses the same ink. These calculations do not replace next-candidate actual ANSI
color and visual inspection. No new payout, fee, disclosure or RNG authority.
