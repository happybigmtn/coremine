# Mega Ball variant follow-up

2026-10-13 UTC. Four ordinary ten-card rounds add a genuine **two-line unboosted receipt** and another **Mega-qualified one-line receipt with a separate ordinary winner**. They do **not** resolve two-Mega settlement, boosted multi-line allocation or payout-cap authority. [Sanitized evidence index](mega-variants-followup.json) records exact raw artifact/frame hashes and proposed narrow requirement bindings; existing game ledgers and their counts were not edited.

## Scope and method

Used owned CDP9358 and two fresh browser profiles. The first profile was created at03:55:57.700 UTC; the owned second browser closed at04:08:16.311 during the fifth attempt's entry screenshot. Total observed campaign browser span was12m18.611s, within the15-minute limit. Four actual rounds completed; the fifth attempted discovery did not reach purchase or StartGame. No further browser was started. Browser closure cause is unknown; Chrome's owned process exited0 and the companion retained the page/context/browser-closed failure.

Read REA.md and inspected installed6.2.0 browser help/schema independently from source6.4.0. Installed schemas have no coordinate/drag actions. Actual native interactions used the owned companion with fresh per-control bounding boxes, validated per-purchase balance and total, passive actual iframe WebSocket/CDN capture, and timestamped JPEG screencast frames. Reduced motion was explicitly no-preference, service workers were retained and no speed control, outcome, timing or runtime coverage instrumentation was changed. Headless Chromium used1440×1100; profile2 disabled site-isolation trials to make the already loaded iframe attachable. That is a browser-process environment difference, not an asserted native reference environment.

This follow-up did not successfully execute a REA game-iframe observation. Actual frame provenance is companion evidence: `https://showcase.evo-games.com`, `/frontend/evo/r2/`, public table `RngMegaBall00001`. `discovery-3/network.json` retains12 actual loaded CDN script bodies and zero dropped events, including613252-byte `rngmegabal.f85408b9.js`, SHA-256 `7548031dd3f6f7ea9c1d24ac265301580e690d869c0affc5d4cc6ba6bf9110e2`. Later already-loaded rounds retain game traffic; they do not recapture unloaded/new CDN bytes by inference.

## What the actual configuration exposed

The native board showed20c per card, bundles1/10/25/100, advertised card limits1c–$100, the How To Play maximum400 cards, six payout levels1/2/3/4/5/6+ lines and MAX PAYOUT$500,000. All four purchased books actually cost$2 for ten distinct20c cards. Bounds, higher-card bundles and cap settlement were not exercised here.

Help says one or two Mega Balls. The received native recent-history State includes a prior pair23×10 and16×5, supporting two-ball availability in this table's history. That remote historical result is **not an owned two-Mega round**. The actual settings overlay showed ALL SOUNDS/GAME EFFECTS/MUSIC only; no Mega-count choice appeared there or on the inspected betting board. Report this as **no exposed player selector found in this journey**. An exact `numMegaBalls` configuration value/key was not recovered, and this does not establish that two-Mega is configuration-only, globally inaccessible or selected by any particular server policy.

The initial How To Play drawer is onboarding/help discovery, not tutorial gameplay. Loaded static code has second-PowerBall presentation branches; their presence is static support, not proof of execution. No tutorial or synthetic outcome is counted in the four rounds.

## Complete ordinary accounting witnesses

Every row below binds its intended native ten-card purchase,200c debit, fresh prepared game, all ten exact card identities/grids preserved into GameResult, twenty distinct numbered draws, Mega number/multiplier, native card receipts, credited final balance and restored visible Buy/Repeat controls. Round1 combines `round-1b` purchase with `round-1c` successful native coordinate Play; rounds2–4 each retain their own full segment.

| Round | Before → reserved → final cents | Mega | Native card winners | Gross / net cents |
| --- | --- | --- | --- | --- |
| 1 | 100000 →99800 →99920 | 13×10 | Card5 R5+DLR:100c; Card6 DLR:20c | 120 /−80 |
| 2 | 99920 →99720 →99760 | 2×5 | Card0 C3:20c; Card4 C3:20c | 40 /−160 |
| 3 | 99760 →99560 →99680 | 6×5 | Card1 C1:100c; Card7 R2:20c | 120 /−80 |
| 4 | 99680 →99480 →99500 | 38×10 | Card2 C2:20c | 20 /−180 |

Card indexes are original native purchase order, zero-based. Native display reorders cards during play, so final visual order must not replace their retained identities. Independently decoded all25 little-endian cells and checked actual completed row/column/diagonal membership against the full ordered numbered/Mega draw, then checked each reported native combination. Native winning-card amounts sum to each native gross, and reserved balance plus gross equals final balance. All four `payoutLimitReached` values are false.

Round1's Card5 wins R5 `[6,17,21,33,47]` and DLR `[1,18,0,32,47]`. Mega13 belongs to neither completed line; this genuinely supports the20c×5=100c two-line unboosted return. Its separate Card6 diagonal returns20c. Inspect `round-1c/frames/00074.jpg`: both highlighted lines, independent$1/$0.20 labels, public Mega13×10, YOU WIN$1.20 and balance$999.20 are readable. `frames/00080.jpg` and final.png show restored purchases and Repeat.

Round3's Card1 C1 `[10,5,9,6,1]` contains Mega6×5 and returns100c from20c. Card7 R2 `[5,19,28,32,43]` contains no Mega and remains20c. Inspect `round-3/frames/00119.jpg`: blue5× column, separate ordinary row, independent$1/$0.20 labels, YOU WIN$1.20 and balance$996.80. `frames/00130.jpg` and final.png restore native controls. Native YOU WIN is **gross return**, even though both rounds' aggregate net is−80c; terminal net labels must preserve that distinction.

## Animation and driver limits

Continuous normal screencast sequences cover each draw: round1c88 frames/70.944s, round2141/58.741s, round3140/62.533s and round4159/71.413s. Frame timestamps and content hashes are retained. Median/max gaps respectively are0.464/2.995s,0.242/1.624s,0.258/1.960s and0.270/2.100s. These variable-cadence sequences show numbered-ball motion, marks, multiplier reveal, winning-line display, aggregate feedback and restored controls; they do not establish exact animation timing or fine trajectory parity. Browser software-WebGL/ReadPixels warnings were observed.

Round1's purchase recording has62 frames/50.078s. A decorative DOM Play click failed after the accepted purchase; native control-bound coordinate Play later succeeded. Preserve both segments and the gap. There is no claim of one continuous purchase-through-settlement recording for that first round. The coordinate input role is correct, but the inherited raw round1c scene annotation says card bundle; the proper scene was the purchased book's Play control. Later private driver records distinguish that scene explicitly.

Round4's attempted help-drawer close did not dismiss the settings overlay. Its `settings-closed` name is an intended action name, not an observed closure: subsequent DOM still showed SETTINGS. The actual close control was separately clicked and recorded in settings-dismissal.json during the ordinary draw; no setting value was changed. Some frames are obscured by this overlay. Its final balance and restored controls still reconcile; it is not the preferred clean motion baseline.

Failures remain separate: discovery1 waited for a launcher iframe after official launch opened a mobile-game page; discovery2 could not attach the loaded OOP frame; preliminary round1 rejected a missing separate iframe target under the second profile; round1b's DOM Play timed out after purchase; round5 lost its owned browser before any input. Round5 kept entry/failure/frames/recording but lacks network.json because collector finalization failed. No failed discovery is counted as a completed round or terminal verification.

## Requirements, fixtures and completion boundary

| Requirement | New evidence | State |
| --- | --- | --- |
| MB-buy-10-empty-book and ten-card intent/debit/fresh/total/restored journey | Four exact ordinary books, identity/card bindings and balance reconciliation | Narrow ordinary capture supported; root ledger integration pending |
| MB-outcome-2-ordinary | Round1 Card5 R5+DLR, neither qualified by Mega13 | Ordinary supported; new terminal replay fixture pending integration |
| MB-outcome-1-one-mega | Round3 qualifying Card1 C1; separate Card7 ordinary R2 | Ordinary supported; new terminal replay fixture pending integration |
| MB-journey-two-mega / two-Mega outcome groups | Help/remote history/static branches only | Open; no own complete round |
| MB-outcome-2-one-mega and boosted multi-line groups | No qualifying multi-line card occurred | Open; no allocation rule inferred |
| MB-outcome-2-two-mega / multiplier composition | No own pair occurred | Open; no combined multiplier cap inferred |
| MB-journey-maxpayout500k / cap allocation | Displayed maximum only; four flags false | Open; no clipped/aggregate/per-card cap authority established |
| MB-journey-settings | Actual audio-only settings shown | Observed narrow menu; no global selector absence claim |

Generated two sanitized current-schema fixtures for root's integration, held outside the pack at `/tmp/mega-variants-fixtures/ordinary-two-line-unboosted-001.json` (SHA `e293ce7fc3ac7fc8a156b1b1758dd3a08b5baed3400accda435ec7de34e7fa5e`) and `ordinary-mega-qualified-single-line-001.json` (SHA `bff309583fc80d0e515327bb3759c76ca8892492a08aaddc0a08595fbd2b8b93`). They retain all ten grids, ordered20 draws, one Mega, exact captured20c stake and before/reserved/final/gross/net amounts. No private session/card/game ID is needed. The existing Round/CaptureFixture shape can represent these witnessed one-Mega branches without changing payout guards. Card-line/arithmetic projection was checked independently. Two read-only snapshot invocations also accepted fixture loading in the existing Rust binary (exit0; post-invocation SHA `147a1634126b683a4ef60c00b0126e515220642c080b51d1fda53fbe36deda36`). Generic `--scene deal` bought one card and remained READY instead of replaying the captured ten-card book, so these are fixture-load probes only, not native outcome validation. Complete new packaged replay validation remains pending root. These are ordinary projections, not synthetic outcomes or additional browser evidence.

Capture: partial, four completed ordinary rounds. Specification: partial, narrow new findings. Terminal validation: new fixtures pending root integration; no source/Cargo tests were run by this child. PaperRNG/EDGE/economics/onchain: not started by this task. Keep current two-Mega, boosted multi-line and cap guards until independent policy evidence justifies a change.
