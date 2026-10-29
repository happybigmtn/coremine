Independent read-only source and receipt review found **no blocking accounting, line-orientation or public-Mega gating defect for the two new ordinary Mega Ball witnesses**. The four final colored packaged journeys are independently verified below for the two scoped receipts; winning-card pre-Mega selection coverage remains open. Scope does not close two-Mega settlement, boosted multi-line allocation or payout-cap authority. Capture and specification remain partial; PaperRNG/EDGE/economics/onchain remain deferred.

Reviewed UTC2026-10-13T05:00:38.006467+00:00. No source/Cargo/Git/browser actions were run by this reviewer. Root owns implementation/execution. The candidate index identifies uncommitted binarySHA256`f807378bed09026c63fafca8318b63bb83d070aedba7e840f1a148b3f3b690bd` and source/testdigest`e88c86dbbddc1d9acd7d89f9ed07d6c630c84c081fc0ee12b2cfe1cf3ca5de9e`. Every reviewed source/test file matches that candidate index.

|Reviewed file|SHA256|
|---|---|
| `src/mega_ball/ui.rs` | `8ec145c096dc62562a23a493e32676047a0d9637ea328dd7ca59cd63aeb2b703` |
| `src/mega_ball/rules.rs` | `a6593b86605c637c542e0f9d7d6748c2b85bfd6dc8c1098a5df85fcdd7b73718` |
| `src/mega_ball/app.rs` | `64950daf09a577c9ac0e38519e92eb24f45598767655ef57455891a50cd4b138` |
| `src/mega_ball/capture.rs` | `07867c0425426e87bd5fe96d9339c7c419d51cd7a2daf682fac8fa0885df78a5` |
| `tests/mega_ball.rs` | `a9e7dbd894e64a6d7b767b97c568b9c89adc5793c2d192473623c3be357ecdb2` |
| `games/mega-ball/fixtures/ordinary-two-line-unboosted-001.json` | `e293ce7fc3ac7fc8a156b1b1758dd3a08b5baed3400accda435ec7de34e7fa5e` |
| `games/mega-ball/fixtures/ordinary-mega-qualified-single-line-001.json` | `bff309583fc80d0e515327bb3759c76ca8892492a08aaddc0a08595fbd2b8b93` |

The ordinary factual fixtures match the prior mega-variants projections byte-for-byte: two-line `e293ce7fc3ac7fc8a156b1b1758dd3a08b5baed3400accda435ec7de34e7fa5e`, qualified-single `bff309583fc80d0e515327bb3759c76ca8892492a08aaddc0a08595fbd2b8b93`. The capture report uses zero-based original purchased card identities; the terminal uses1-based CARD labels. Display paging must preserve identities despite the source game’s visual winner reordering.

Independent literal arithmetic and grid decoding agree with the ordinary receipts:

|Witness|Terminal card / line|Cells|Card return|Whole-book accounting|
|---|---|---|---|---|
|Two-line unboosted|CARD6 R5|6,17,21,33,47|100c jointly with DLR|100000−200+120=99920; net−80c|
|Two-line unboosted|CARD6 DLR|1,18,FREE,32,47|Same card’s100c, not another100c|Ten returns `[0,0,0,0,0,100,20,0,0,0]`|
|Two-line unboosted|CARD7 DLR|1,18,FREE,40,41|20c|Gross120c remains separate from selected-card100c/20c|
|Mega-qualified single|CARD2 C1|10,5,9,6,1|20c×1×5=100c; Mega6×5|99760−200+120=99680; net−80c|
|Mega-qualified single|CARD8 R2|5,19,28,32,43|20c; no Mega qualification|Ten returns `[0,100,0,0,0,0,0,20,0,0]`|

`Card::numbers` is column-major. `line_cells` uses row r as `[r,r+5,r+10,r+15,r+20]`, column c as `[5c..5c+4]`, DLR `[0,6,12,18,24]`, DRL `[4,8,12,16,20]`. The renderer loops visual rows then columns with the same column-major lookup and translates0..4→R1..R5,5..9→C1..C5,10→DLR,11→DRL. Thus the named R5/DLR/C1 receipts and their intended painted cells agree; there is no row/column transpose or duplicated shared47/freecenter return.

Public-prefix oracle: CARD6 DLR first completes after numberedball11, R5 after numberedball16; CARD7 DLR after numberedball10. In the qualified fixture, CARD8 R2 completes after numberedball15, while CARD2 C1 cannot complete until visibleball21 (Mega6). Before public Mega, that C1 has four of five cells marked, no completed-line label/background and no qualified6×5 badge.

The UI computes `completed` only from `Card::lines(public_balls())`; FELT_LIGHT background is applied only to the union of those completed line cells. Ordinary hits are GREEN and the latest public draw can be GOLD independently of completed-line background, so that current-ball accent is not a future winning-line claim. `qualified` uses the actual Mega identities but requires the Mega number to be in the public prefix and in one of the completed lines. Round validation forbids repeated numbers across regular/Mega balls, so a future Mega cannot enter `balls.contains()` through a prior numbered draw. The freecenter may complete a public line without being a revealed numbered ball; it does not independently qualify a Mega.

The completed-book selected-card return is displayed only when drawing=false, pending_settlement=false and the active purchase book is empty. Pending/failed settlements therefore do not display speculative returns. Per-card labels use the retained round stake, and whole-book header/settlement message preserve gross120c and net−80c. The source state's 20 regular marks →1.25s Mega arrival →0.6s impact hold →credit is a declared compressed terminal presentation, not provider-baseline timing parity. Explicit skip/reduced mode may complete cosmetic motion immediately but still uses the same public final evidence/accounting.

The new `ordinary_two_line_and_qualified_line_keyboard_replays_preserve_each_card_receipt` test meaningfully validates both exact ten-return vectors and both captured balances, menu highlight/Enter semantics, repeated Enter rejection, all retained card identities, public20-ball hold/Mega arrival/600ms delayed credit, both motion modes, both64×22/132×40 sizes, every card’s own return, named winning lines/qualification,120gross/−80net and no extra settlement after skip/tick. These are journey and outcome checks against the independent ordinary projections.

Residual verification limits: this test leaves CARD1 selected during the pre-Mega assertions, so the winning CARD2’s absence of C1/6×5 specifically before visible21 is source-reviewed but not directly asserted by that test. Neither the new test nor plain rendered text alone verifies exact background-color membership. Source style/coordinate review supports the intended highlight, but full visual-style parity remains unclaimed. No data from these witnesses justifies removing the two-Mega, boosted multi-line or over-cap refusal guards; they remain present in `Round::returns/gross` and the retained unresolved-branches test.


The retained final Cargo log contains152 named passing tests, including all11 Mega tests and the new ordinary two-fixture journey. Command logs match the hashes in `commands.json`; root test/Clippy-with-Dwarnings/build each exited0. This reviewer parsed/read the Mega test section and verified complete-log named count/hash, without running Cargo. Historical `before-effect-expiry-checks/` logs remain separate from the final candidate.

The first four process captures inherited host `NO_COLOR=1`. They are preserved under `research/evidence/terminal/dream-mega-receipts-v1/without-color/`; they establish text, journey and accounting only. Independently parsing a selected primary receipt's serialized terminal state with the installed pinned xterm gives no RGB sequences and default foreground/background modes, corroborating the color limitation. They do not verify colored line highlights.

|Preserved text-only capture|SHA256|Frames|Public Mega|Credit|Primary100c|Secondary20c|
|---|---|---|---|---|---|---|
| `native-mega-ordinary-mega-qualified-single-line-001-132.json` | `fee9adcc88dec0ffe84510ce203a1ac9ef564d9809a80dcad6f3a1a9d354c72e` |416|(358, 12270)|(375, 12890)|(381, 13110)|(400, 13620)|
| `native-mega-ordinary-mega-qualified-single-line-001-64.json` | `62167f9ed01deed26435bb5e7f7584e3016b27aa51457c34190eec514c1b53e9` |425|(364, 12270)|(381, 12860)|(388, 13100)|(408, 13610)|
| `native-mega-ordinary-two-line-unboosted-001-132.json` | `2cfa5ac541586a3b6c97c30be460ed5e86668bbb5a00ed589f6f5467ab33f04d` |417|(360, 12300)|(376, 12880)|(387, 13120)|(401, 13600)|
| `native-mega-ordinary-two-line-unboosted-001-64.json` | `fc46cb53269da36790b9c431da0a5b341425e9c94e09f630d612223a4991e019` |424|(365, 12280)|(382, 12880)|(393, 13110)|(408, 13600)|

All four exit0/nottruncated, identify the reviewed f807 candidate and record each planned input as dispatched. Their stable winning-card panels show CARD6 R5/DLR and CARD7 DLR with `Mega none`, or CARD2 C1/`Mega6×5` and CARD8 R2/`Mega none`. Primary returns100c, secondary20c, whole120c/net−80c and final wallets99920/99680 remain distinct. All public buffer prefixes were scanned: no qualified6×5 before the public Mega, and no whole return/card return before credit. These cases keep CARD1 selected during the draw, so they cannot independently close the winning-card-preMega label/style gap. Root reran the ten new Dream/Mega cases with explicit `NO_COLOR:""`; the next section binds the completed corrected color captures, with the same binary/source.


Final colored integration inspection: all four replacement captures explicitly set `NO_COLOR:""`, identify the same reviewed binaryf807…, exit0, retain every planned input as dispatched and report `truncated=false`. Source/test hashes remain unchanged. The refreshed source/test/scenario digest is `e88c86dbbddc1d9acd7d89f9ed07d6c630c84c081fc0ee12b2cfe1cf3ca5de9e`; scenario-only color correction changed that guard digest while retaining the binary. The earlier ten text-only captures remain preserved under `without-color/` and are not relabeled as visual evidence.

|Final colored capture in `research/evidence/terminal/dream-mega-receipts-v1/`|Frames|Public Mega|Credit|Primary100c|Secondary20c|
|---|---|---|---|---|---|
| `native-mega-ordinary-mega-qualified-single-line-001-132.json` |433|(373, 12270)|(390, 12860)|(397, 13100)|(417, 13610)|
| `native-mega-ordinary-mega-qualified-single-line-001-64.json` |443|(381, 12270)|(399, 12880)|(406, 13100)|(426, 13600)|
| `native-mega-ordinary-two-line-unboosted-001-132.json` |432|(372, 12290)|(389, 12880)|(400, 13110)|(415, 13600)|
| `native-mega-ordinary-two-line-unboosted-001-64.json` |443|(382, 12270)|(400, 12880)|(411, 13100)|(426, 13600)|

- `native-mega-ordinary-mega-qualified-single-line-001-132.json` SHA256`aee948fa319a6620b5e55bf7184c99812b8749dea8c95d800723e649c39866d0`.
- `native-mega-ordinary-mega-qualified-single-line-001-64.json` SHA256`1f2ef78826a392f893c149eb893a5e0afe022a06ae92f15bee547e18b12d9808`.
- `native-mega-ordinary-two-line-unboosted-001-132.json` SHA256`e7baa28115ebe9881a516377ee27964cb48b744c660868b85ac6bd8e69642067`.
- `native-mega-ordinary-two-line-unboosted-001-64.json` SHA256`758a52a1f5300d9adeab01718372e8f138fe2cbe0b799a6edaa55c10216be12e`.

All rendered public buffers were scanned for money/reveal boundaries. Both sizes show `1000.00→998.00→999.20` for two-line and `997.60→995.60→996.80` for qualified-single. Header gross is `$1.20`, net is `-$0.80`; selected primary/secondary card returns remain `$1.00`/`$0.20`. The20-number public phase shows unknown Mega number/multiplier and zero return; the public Mega appears approximately12.27–12.29s after process start, followed by credit12.86–12.88s. No whole/card return appears before settlement. No qualified6×5 badge appears before the public Mega. Those prefix scans cover the card actually displayed; they do not close the still-unselected winning-card pre-Mega branch.

Independent color inspection reconstructed stable selected-card `serialized_state` with the installed pinned `@xterm/headless` parser, without running the binary. It probed all25 visual cell centers against literal receipt geometry: completed-cell background RGB24/76/65, remaining grid background RGB16/55/49. Numeric cells use coordinates relative to the CARD panel, not a provider scene-coordinate assumption. Results at both64×22 and132×40:

|Selected receipt|Expected/observed light-background cells (1-based row,column)|Observed mismatch count|
|---|---|---|
|CARD6 R5+DLR|`(1,1),(2,2),(3,3),(4,4),(5,1),(5,2),(5,3),(5,4),(5,5)`|0/25 in each size|
|CARD7 DLR|`(1,1),(2,2),(3,3),(4,4),(5,5)`|0/25 in each size|
|CARD2 C1|`(1,1),(2,1),(3,1),(4,1),(5,1)`|0/25 in each size|
|CARD8 R2|`(2,1),(2,2),(2,3),(2,4),(2,5)`|0/25 in each size|

Stable primary/secondary style frames are respectively403/418(132two-line),414/429(64two-line),400/420(132qualified) and409/429(64qualified). For qualified CARD2 only the actual Mega6 cell `(4,1)` has gold foreground RGB218/184/113; unqualified CARD6 has no gold foreground cell at settled display. Thus qualification accents the correct identity and the shared47/freecenter intersections are painted once, with no extra cell classified as a completed line. This narrows the prior plain-text style-verification limitation to the unexercised pre-Mega winning-card view and other variants. Source/native style uses shared felt and gold rather than the provider's blue-qualified-column appearance; this is an original terminal design adaptation, not pixel/color parity.

Scoped completion: two ordinary fixtures integrated; literal per-card accounting/named lines/public reveal and final cell styles verified in focused tests and four colored packaged journeys. Overall capture/specification remain partial; two-Mega, boosted multi-line and cap refusals remain. Root's broader candidate index owns full-suite/kernel/process admission; this independent report verifies only the stated Mega scope. Freeze this report against the final artifacts above.
