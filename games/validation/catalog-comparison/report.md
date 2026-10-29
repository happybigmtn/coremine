# Independent eleven-game REA comparison

Audit completed against `b5f8756bb065e2fc5ee2a6c9e044d36fc102e867` on 2026-10-13 UTC / 2026-10-12 US/Eastern. **All eleven games are playable local implementations; none is a fully verified faithful replica.** Capture, specification and terminal parity remain partial for every game. PaperRNG authority, EDGE economics and onchain integration are deferred, as requested.

This is an independent evidence comparison, not a new full outcome-capture campaign. I inventoried every source ledger row and game pack, independently verified actual retained CDN bytes, reviewed representative ordinary receipts/frames and native implementations, checked the admitted candidate/log identities, and produced 66 fresh terminal buffer snapshots. I did not edit source, Cargo files, existing ledgers or Git. New raw/native images are private evidence. The structured [report](report.json), [complete case matrix](case-matrix.json), [custody](custody.json), [source and recording index](source-and-recording-index.json) and [fresh native snapshot index](native/index.json) retain precise scope and provenance.

## Exact candidate and verification boundary

The existing validation campaign binds source commit `8a7b1abdc74a0829251eb0b296f9cb8c4665cc53`, binary SHA-256 `32cda6a4508dc4665038c07e67d25f352760ca3b8308bb258f0bdd4fd5982825`, and its 99 enumerated source/test inputs with digest `00fbaca55d8e5a45efb01b5dc479008c13bf14e2cd6347ee666a62b7014ec6dd`. All 99 current bytes and the current binary match. The checkout began clean; audit output is now the only intended dirtiness. Retained test/build/Clippy log hashes match; the test log contains 129 named passes. The existing 24 REA process recordings and 58 semantic checks pass their stated finite checks, with separate PTY cleanup and theme-restart evidence. No expensive Cargo campaign was repeated.

**The input guard is incomplete:** all three Craps runtime replay JSONs are outside the 99-file manifest, while all 18 sibling fixture JSONs are included. Process parameters bind the fixture path, not its bytes, and `filesystem_observation_paths` is empty. This prevents a complete before/after identity claim for those replay inputs; it does not invalidate unrelated code tests. Current fixture hashes are retained in [custody](custody.json); they cannot retroactively prove their campaign-time bytes. See AUD-002 and [scripts/validate-candidate.py:17](../../../scripts/validate-candidate.py).

A named test passing is evidence for its assertions. It does not certify an omitted control, unobserved target, distinct variant or unseen animation. In particular, a green packaged check did not detect the persistent Blackjack balance being clipped (AUD-001). The 66 new seed-42 Retro snapshots cover 132×40 and 64×22 menus/deal times, but are synthetic snapshots—not fresh ordinary games or a complete continuous keyboard journey.

## REA and evidence provenance

Installed REA **6.2.0** was checked independently of local `tools/rea` **6.4.0**, source commit `bb266226707135ad9f181e6c3afd6af0ef62fb22`. Installed Zod browser/process domain schemas were exported as JSON with input semantics under `research/evidence/catalog-comparison/environment/`. CLI wrapper schemas use an `inputJson` boundary and are not interchangeable with domain schemas. Failed command/schema attempts remain retained; the CLI name mismatch is not proof that a separately exposed MCP tool is unavailable.

The installed browser schema has no explicit coordinate or drag action. Its reduced-motion default is `reduce` and service-worker default is `block`. The selected ordinary campaigns explicitly use `no-preference` / normal motion with normal owned Chromium profiles, passive network/screencast recording, and no V8 timing instrumentation or outcome replacement. Companion CDP drivers provide scene-specific canvas geometry and actual request/debit identity. Actual OOPIF REA `target_not_allowed` failures are retained; launcher-only REA inspection is not upgraded to game-frame evidence. Full game bytes and ordinary receipts come from the companion actual iframe/CDN boundary.

Every game has independently retained main-script bytes whose SHA matches its declaration. American Roulette and XXXtreme deliberately share main artifact SHA `5ccf…a10b`; separate American-family raw copies, its own mapper/configuration and its own receipts verify that identity. It is not an inherited sibling capture. Craps whole-bundle analysis was terminated; isolated payout-module analysis stays **partial**. Lightning Baccarat, Golden Wealth and Dragon Tiger have bounded loaded-script static analyses; static success never proves ordinary settlement. Other packs have actual main bytes and narrower static/module inspection without a fully admitted import graph.

The selected normal-motion recordings retain actual timestamps and variable cadence. Three sampled frame hashes per campaign independently match. Maximum gaps are retained—about 7.0 seconds in Blackjack and 5.2 in Lightning Blackjack—so these are not fixed-FPS films. This audit did not review every frame or establish that every gap overlaps an animation. Filenames such as `fresh-result.png` can show a mid-spin scene because network freshness precedes public visual revelation; round receipt, public reveal and restored-control readiness must be distinguished. See [recording index](source-and-recording-index.json).

Classification used below and in JSON: **verified ordinary match** applies only to the explicitly fixture-bound semantic slice, not the entire game; **ordinary observation** is an observed fact without automatic native closure; **tutorial-only**, **static/help inference**, **synthetic/local-only**, **deliberate adaptation**, **missing implementation**, **contradiction**, and **unresolved capture** stay separate. No ledger closure was changed.

## Catalog counts and separate completion states

These are ledger-row counts, not independent rounds, unique exercised targets or fidelity percentages. Multiple rows can reuse one witness; ordinary configuration discovery is also an ordinary observation. The 4,102 rows contain 316 marked verified: **267 ordinary, 28 tutorial, 17 official-description and 4 static-inference**. There are **3,768 open** and **18 documented N/A** rows. The existing index links 224 rows to limited native tests; those links retain each assertion’s original scope. Mega Ball additionally has 36 separately open discovery requirements, outside its 119 core cases.

| Game | Ledger rows | Ordinary | Tutorial/help/static | Open | N/A | Existing native-linked rows |
|---|---:|---:|---:|---:|---:|---:|
| Craps | 1325 | 49 | 28 | 1248 | 0 | 47 |
| Baccarat | 382 | 17 | 0 | 365 | 0 | 8 |
| XXXtreme Lightning Roulette | 679 | 2 | 0 | 677 | 0 | 2 |
| Lightning Blackjack | 96 | 11 | 0 | 85 | 0 | 11 |
| Lightning Baccarat | 150 | 47 | 9 | 94 | 0 | 39 |
| Golden Wealth Baccarat | 159 | 49 | 6 | 94 | 10 | 38 |
| Mega Ball | 119 | 16 | 0 | 103 | 0 | 14 |
| Dream Catcher | 109 | 12 | 0 | 97 | 0 | 12 |
| Dragon Tiger | 135 | 45 | 6 | 76 | 8 | 35 |
| Blackjack | 265 | 8 | 0 | 257 | 0 | 7 |
| American Roulette | 683 | 11 | 0 | 672 | 0 | 11 |

| Completion boundary | All eleven games |
|---|---|
| Capture | Partial, independently owned evidence; core and advanced ordinary branches remain open. |
| Specification | Partial, evidence-linked requirements with unresolved policies and adaptations. |
| Terminal validation | Bounded named tests/process slices pass; full parity open; new functional/presentation defects found. |
| Engine integration | Deferred; local models provide no PaperRNG/production authority or real EDGE ledger. |

Baccarat commission A–F and no-commission G–L are separate configurations; only Commission A has the complete ordinary loss journey. Lightning/Golden Baccarat and standard/Lightning Blackjack do not inherit sibling coverage. Roulette zero maps and Dream multiplier continuations are independent. Some ledger/index variant labels remain generic (`standard`, `lightning`, Mega `undiscovered`) despite discovered configurations; the original values and this uncertainty are retained rather than silently rewriting source ledgers.

## Highest-priority discrepancies

**P0** means a core replica qualification gate, not a claim of a security exploit. **P1** means a functional, accounting, independent-coverage or admission gap. **P2** means presentation/timing, metadata or deliberately deferred shared infrastructure. Twenty findings are recorded with requirements, game ownership, local issue links and next decisive validation in [report.json](report.json).

- **AUD-001 · P1 · Persistent Blackjack finances are clipped.** src/blackjack/ui.rs:38 allocates three rows including borders for the two-line header at :48–62; only the title fits. Both fresh supported-size buffers and ordinary admitted settled PTY omit Balance. Next: Increase/render the finance row and assert visible $999 settled balance, active and net at 64×22 and 132×40. Evidence: [src/blackjack/ui.rs:38](../../../src/blackjack/ui.rs), [research/evidence/terminal/suite-catalog-v6/native-blackjack-capture.json](../../../research/evidence/terminal/suite-catalog-v6/native-blackjack-capture.json).
- **AUD-002 · P1 · Three runtime replay fixtures are outside candidate admission.** scripts/validate-candidate.py:17–25 discovers fixture directories from Rust module names; Craps uses root modules. All three Craps JSONs are missing from the 99-file guard, while 18 sibling fixtures are included. Process filesystem observations are empty; path arguments alone do not bind input bytes. Next: Index every catalog fixture and scenario input, bind before/after hashes, and re-admit affected Craps replays; retain unaffected named tests. Evidence: [scripts/validate-candidate.py:17](../../../scripts/validate-candidate.py), [scripts/index-terminal-validation.py:18](../../../scripts/index-terminal-validation.py).
- **AUD-003 · P0 · Essential Mega payout branches remain unavailable.** Two-Mega payouts, some boosted multiline payouts and cap allocation return errors. App reserves stake and enters pending settlement rather than restoring normal controls. Transparent refusal is appropriate while unknown, but is incomplete replica behavior. Next: Capture independent ordinary branch receipts and implement verified payout/restore behavior; verify no double credit and held principal. Evidence: [src/mega_ball/rules.rs:103](../../../src/mega_ball/rules.rs), [src/mega_ball/app.rs:223](../../../src/mega_ball/app.rs).
- **AUD-004 · P0 · Earned Lightning credit has not been spent in ordinary play.** Ordinary witness proves earning future 6×, not allocation/payout/expiry on the following hand. Local qualification/proportional allocation policies are hypotheses. Next: Capture earned-credit next-round spend with principal/fee/carry identities and public settlement; add native journey fixture. Evidence: [games/lightning-blackjack/validation/capture-index.json](../../../games/lightning-blackjack/validation/capture-index.json), [src/lightning_blackjack/rules.rs:44](../../../src/lightning_blackjack/rules.rs).
- **AUD-005 · P0 · Core boosted winning payout is unverified.** Only two normal ledger rows close the reliable Straight17 loss journey. A failed unboosted-win harness and normal animation sequence do not prove boosted straight settlement. Next: Capture ordinary boosted winning straight plus mixed book; reconcile public chain/double events, result and late settlement. Evidence: [games/xxxtreme-lightning-roulette/coverage.json](../../../games/xxxtreme-lightning-roulette/coverage.json), [games/xxxtreme-lightning-roulette/SPEC.md](../../../games/xxxtreme-lightning-roulette/SPEC.md).
- **AUD-006 · P0 · PassOdds late settlement has conflicting balances.** PassOdds $.50 attached to established point eight is observed. A subsequent seven shows UI $998.00 versus later internal DemoBalance $999.00 and LASTWIN $1.00; attachment is not clean odds-payout proof. Next: Capture complete public receipt chain and late credits through ready controls; preserve both values and do not select a preferred result by static inference. Evidence: [games/craps/parallel-passodds-discrepancy.json](../../../games/craps/parallel-passodds-discrepancy.json), [games/craps/coverage.json](../../../games/craps/coverage.json).
- **AUD-007 · P1 · Observed Cash Out control is absent.** Opening ordinary KH/3H with dealer QS offers $.50 Cash Out. Terminal decision roster has no cash-out operation or pricing boundary. Offer visibility alone does not establish accepted cash-out settlement. Next: Capture acceptance, amount, balance and controls; implement its verified availability/acceptance and explicitly leave pricing hypotheses open. Evidence: [research/evidence/blackjack/ordinary-complete-v1/opening-cards.png](../../../research/evidence/blackjack/ordinary-complete-v1/opening-cards.png), [games/blackjack/specs/product.md](../../../games/blackjack/specs/product.md).
- **AUD-008 · P1 · Effective capped side increments differ.** Aged-shoe mixed capture accepts $.60 of intended $1 side stake after $3 mains; native eligibility/place atomically rejects oversized increments. Failed target-total assertion is preserved. Next: Record intended/accepted effective increment and exact mixed settlement, then implement cap clipping where observed. Evidence: [games/baccarat/exceptions.json](../../../games/baccarat/exceptions.json), [research/evidence/baccarat/ordinary-roster-mixed-v1/failure-final.json](../../../research/evidence/baccarat/ordinary-roster-mixed-v1/failure-final.json).
- **AUD-009 · P1 · Multi-table dealing is reduced to selected shoe.** Local twelve-table selection exists, but dealing only selected shoe does not implement Evolution simultaneous joined-table round/accounting coordination. Next: Capture two joined shoes with distinct books and one deal, public result order and shared balance; implement coordinator with exactly-once settlements. Evidence: [games/baccarat/exceptions.json](../../../games/baccarat/exceptions.json), [src/baccarat/app.rs:197](../../../src/baccarat/app.rs).
- **AUD-010 · P1 · Held replay constructor accepts unsupported odds cap.** from_captured_state accepts 3× light and 6× dark odds, but interactive odds() enforces 1×. Current admitted held fixture has zero odds, so its result is unaffected. Next: Use the same configuration authority in both constructors; assert rejection above observed cap and acceptance at cap. Evidence: [src/demo.rs:245](../../../src/demo.rs), [src/demo.rs:378](../../../src/demo.rs).
- **AUD-011 · P1 · Settled mixed wagers lose individual result attribution.** These UIs show aggregate gross/net and emptied current books; they do not show each finished wager principal/fee/gross/net or winner chip collection. Model settlements exist, so financial tests can pass while players cannot inspect which bets paid. Next: Persist a completed-book result view and targeted win/loss/return cues; verify all target rows reconcile to aggregate and balance for mixed captures. Evidence: [src/baccarat/ui.rs:43](../../../src/baccarat/ui.rs), [src/boosted_baccarat/ui.rs:152](../../../src/boosted_baccarat/ui.rs).
- **AUD-012 · P2 · Chip pulse targets card stage and also runs on failure.** Shared place() attaches the chip effect to stage_area, set to card row; betting rows are a different area. The effect runs after either Ok or Err. Next: Animate only accepted wager target; assert rejected placements change neither balance nor target arrival cue. Evidence: [src/boosted_baccarat/app.rs:240](../../../src/boosted_baccarat/app.rs), [src/boosted_baccarat/ui.rs:51](../../../src/boosted_baccarat/ui.rs).
- **AUD-013 · P0 · Ordinary multiplier continuation is missing.** 2×/7× continuation, stake retention and eventual chain settlement are central implemented hypotheses, but the ordinary all-six number-two witness never exercises them. Next: Bounded ordinary continuation through numbered win with unchanged principal, no duplicate debit and exact chain payout; replay through keyboard journey. Evidence: [games/dream-catcher/SPEC.md](../../../games/dream-catcher/SPEC.md), [games/dream-catcher/coverage.json](../../../games/dream-catcher/coverage.json).
- **AUD-016 · P1 · Cap allocation and fractional economics lack authority.** Roulette settle() directly credits multiples with no aggregate-cap guard; other games use provisional cap basis or pending settlement. Exact cap/profit-versus-gross allocation and fractional rounding are not independently witnessed. Next: Document cap basis from actual configuration/help, capture decisive accepted boundary receipts when feasible, and guard unsupported over-cap inputs without inventing payouts. Evidence: [src/american_roulette/rules.rs:390](../../../src/american_roulette/rules.rs), [src/xxxtreme_lightning_roulette/rules.rs:352](../../../src/xxxtreme_lightning_roulette/rules.rs).

## Per-game comparison and decisive next capture

### Craps

**Own roster/variant:** 28 base targets plus 24 parent-specific odds targets; enablement/outcomes remain individually open.

**Verified ordinary slice:** Ordinary 26-target mixed book, total-five settlement and working/off retention; separate Come travel/eleven and Pass-eight held-contract witness. Tutorial 28 labels are isolated.

**Terminal equivalent:** Compact board has regional stake badges, wager list, contract travel and attached odds; dice faces/public totals and TachyonFX pulses. Local rule tests do not establish all 1,325 browser cases.

**Open or differing:** Resolve contradictory late PassOdds balance, then every own-point contract travel, adjacent parent odds attachment/removal/win/loss, working/default/retention/quota, fractional rounding and recovery. Manual shooting has two failed drag attempts and stays bounded.

**Next decisive validation:** One receipt-bound PassOdds cycle with public parent ID, odds debit, fresh dice, late credit, balance and restored controls; preserve both conflicting receipts.

**Adaptations/unknowns:** Keyboard shooting; compressed roll timing; local cent rounding and some contract policies remain provisional.

Evidence and ownership: [case ledger](../../../games/craps/coverage.json), [specification](../../../games/craps/specs/terminal.md), [native owner](../../../src/demo.rs), [local issue](../../../.scratch/edge-suite/issues/02-craps.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Baccarat

**Own roster/variant:** Commission A–F: nine bets; no-commission G–L adds Super Six. Multiple simultaneous wagers are implemented locally..

**Verified ordinary slice:** Commission A ordinary Player $1 loss against natural Banker nine, fresh round, balance, rebet and undo. Configuration discovery supports both rosters; it is not no-commission gameplay.

**Terminal equivalent:** Shared bet/chip popups, multiple BTreeMap stakes, twelve local tables, staged Player/Banker faces and totals; aggregate result, chronological roads and selected-table dealing are incomplete equivalents.

**Open or differing:** Aged-shoe accepted side increment $.60 versus intended $1 differs from native atomic rejection; selected-shoe-only deal differs from multi-table coordinator; no ordinary no-commission Banker-six/Super-Six settlement; full roads/cut/shuffle/free-hand batches open.

**Next decisive validation:** Scene-specific side placement on aged shoe with accepted increment and complete mixed settlement, then independently join G–L for Banker-six/Super-Six.

**Adaptations/unknowns:** Road chronology, local table coordinator, shoe burn/cut and compressed timing; no inherited boosted-Baccarat proof.

Evidence and ownership: [case ledger](../../../games/baccarat/coverage.json), [specification](../../../games/baccarat/specs/terminal.md), [native owner](../../../src/baccarat), [local issue](../../../.scratch/edge-suite/issues/03-baccarat.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### XXXtreme Lightning Roulette

**Own roster/variant:** 157 inferred base targets; only Straight 17 placement independently observed.

**Verified ordinary slice:** Straight 17 $.10 ordinary loss, normal-motion yellow/chain/double/wheel sequence and receipt-bound controls restoration. Separate failed harness exposes an unboosted win but does not close boosted settlement.

**Terminal equivalent:** Keyboard target selection, chip-labelled grid, wheel/ball arc and gated yellow/chain/double events, per-bet result rows; broad topology and local generator are not ordinary verified.

**Open or differing:** Actual boosted winning straight and mixed winning book are absent; per-target topology/enablement/debits, racetrack/finales/favorites/autoplay/speed/recovery and cap allocation open; local boost distribution is synthetic.

**Next decisive validation:** Independently accepted mixed book including straight/non-straight with ordinary winning boost; capture chain/double identities and exact payout/balance before and after late credit.

**Adaptations/unknowns:** 4.6-second compressed spin versus roughly 18.6-second observed sequence; synthetic lightning probabilities and inferred zero-region topology.

Evidence and ownership: [case ledger](../../../games/xxxtreme-lightning-roulette/coverage.json), [specification](../../../games/xxxtreme-lightning-roulette/SPEC.md), [native owner](../../../src/xxxtreme_lightning_roulette), [local issue](../../../.scratch/edge-suite/issues/04-xxxtreme-lightning-roulette.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Lightning Blackjack

**Own roster/variant:** One-seat Lightning Main, mandatory 100% fee, carryover credit and decision-dependent extra stakes.

**Verified ordinary slice:** Ordinary $1 stake + $1 fee, ten/ten versus dealer 26, gross $2, balance $1000 and future qualifying 6× credit. This does not prove spending that credit.

**Terminal equivalent:** Fee-aware main betting, opening-deal motion, public-only decision/reveal core and carry badge. r explicitly calls fee-aware place(previous_stake); suspected repeat-fee omission was cleared.

**Open or differing:** Next-hand LightningMain allocation/payout/expiry, partial allocation, natural qualification, split/double/insurance and extra-fee policies remain unverified. Quote probabilities remain local synthetic.

**Next decisive validation:** Use earned 6× in a new ordinary hand with request-level principal/lightning allocation, debits, public decisions, result, payout, balance and carry disposition.

**Adaptations/unknowns:** Shared standard-Blackjack mechanics are reusable implementation, not inherited variant evidence; local quote distribution.

Evidence and ownership: [case ledger](../../../games/lightning-blackjack/coverage.json), [specification](../../../games/lightning-blackjack/specs/product.md), [native owner](../../../src/lightning_blackjack), [local issue](../../../.scratch/edge-suite/issues/07-lightning-blackjack.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Lightning Baccarat

**Own roster/variant:** Five individually accepted targets; 20% fee; own Lightning card-count/multiplier configuration.

**Verified ordinary slice:** All five $1 stakes debit $6; unboosted Banker gross $1.95 and boosted 8× gross $8.95 independently recorded; rebet/undo and selection order observed.

**Terminal equivalent:** Shared five-row mixed-wager panel, selection stage then ordered card reveals, fee badge and aggregate payout. A placement pulse targets the card stage, including failed placements, rather than the successful target.

**Open or differing:** Tie and pair winning economics remain mostly official-help/static inference; qualifying duplicate matches, multiplier combination/cap allocation and exact fractions open. Aggregate-only results and wrong-area chip pulse reduce presentation fidelity.

**Next decisive validation:** Ordinary winning pair/Tie book with per-wager principal/fee/gross, selected identities, matches and restored controls; inspect overlap without forcing outcomes.

**Adaptations/unknowns:** Local selection probabilities, compressed motion, simplified roads/shoe and unresolved cap allocation.

Evidence and ownership: [case ledger](../../../games/lightning-baccarat/coverage.json), [specification](../../../games/lightning-baccarat/specs/terminal.md), [native owner](../../../src/lightning_baccarat), [local issue](../../../.scratch/edge-suite/issues/05-lightning-baccarat.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Golden Wealth Baccarat

**Own roster/variant:** Five separately accepted targets; 20% fee; exactly five Golden selections and own 2/3/5/8 multipliers.

**Verified ordinary slice:** Fresh 18→19 all-five $1 mixed book debits $6; Banker Golden 3× gross $3.95; balance $995.85; rebet $989.85 and undo restore $995.85. Earlier target-mismatch failures retained.

**Terminal equivalent:** Shared boosted presentation with own five-card selection policy and configuration; fee-aware editing and aggregate result. Per-bet result visibility and target pulse are missing as in shared UI.

**Open or differing:** Pair/Tie wins, duplicate rank/suit identity and combining multiple Golden matches, rounding and cap allocation remain open. Cannot inherit Lightning Baccarat outcomes.

**Next decisive validation:** Own Golden multi-match/pair/Tie winning receipt with independent multiplier identities and per-wager settlement; retain uncertain cases rather than infer from sibling.

**Adaptations/unknowns:** Synthetic quote probabilities, compressed timing, simplified roads/shoe and cap pending state.

Evidence and ownership: [case ledger](../../../games/golden-wealth-baccarat/coverage.json), [specification](../../../games/golden-wealth-baccarat/specs/terminal.md), [native owner](../../../src/golden_wealth_baccarat), [local issue](../../../.scratch/edge-suite/issues/08-golden-wealth-baccarat.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Mega Ball

**Own roster/variant:** Card bundles/portfolio up to 400; configurable price; numbered-ball and one/two-Mega branches; 119 core cases plus 36 separately open discovery requirements.

**Verified ordinary slice:** Clean one-card $.20 debit, fresh normal ball draw, loss, balance $999.80 and restored purchase controls. Ten-card $2 book/$2.20 gross win is retained, with final harness LAST WIN/TOTAL BET readiness ambiguity.

**Terminal equivalent:** Bundle popup, card grid paging, sequential numbered balls, distinct Mega reveal, line marking and aggregate result; pending settlement is a transparent unresolved state, not a faithful complete branch.

**Open or differing:** Two-Mega payout explicitly refuses settlement; boosted multiline/cap allocation also refuses uncertain cases and reserves stake. Generator always creates one 5× Mega. Price/control/generation/sort/filter and full 400-card journeys open.

**Next decisive validation:** One ordinary two-Mega or boosted multiline winning receipt including all cards, winning line identities, multiplier application, total gross/net/balance and restored controls; implement corresponding payout after evidence.

**Adaptations/unknowns:** Local card generator and one-Mega 5× distribution; compressed numbered-ball cadence; pending branches remain incomplete.

Evidence and ownership: [case ledger](../../../games/mega-ball/coverage.json), [specification](../../../games/mega-ball/specs/product.md), [native owner](../../../src/mega_ball), [local issue](../../../.scratch/edge-suite/issues/12-mega-ball.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Dream Catcher

**Own roster/variant:** All six numbered targets independently placed; 54-sector help roster; 2×/7× continuation branches.

**Verified ordinary slice:** All six $.10 stakes debit $.60; ordinary number 2 gross $.30, net −$.30 and controls restored; no ordinary multiplier continuation witness.

**Terminal equivalent:** Six stake regions, wheel/pointer, multiplier continuation and retained book, manual/automatic continuation; local sequence fixtures cover logic but not browser parity.

**Open or differing:** 2×/7× stake retention and chained payout, automatic five-second/manual restart, chain/cap basis, all other number wins, speeds/autoplay/stop/recovery remain open.

**Next decisive validation:** Bounded ordinary 2× or 7× continuation through eventual numbered result with unchanged wager book, no second debit, correct chain product and restored controls.

**Adaptations/unknowns:** 3.4-second spin; provisional 20,000×/USD500,000 cap basis and local wheel demonstration.

Evidence and ownership: [case ledger](../../../games/dream-catcher/coverage.json), [specification](../../../games/dream-catcher/SPEC.md), [native owner](../../../src/dream_catcher), [local issue](../../../.scratch/edge-suite/issues/11-dream-catcher.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Dragon Tiger

**Own roster/variant:** Four individually accepted targets: Dragon, Tiger, Tie, Suited Tie; own seven chip denominations.

**Verified ordinary slice:** All four $1 ordinary debit, Dragon 8 vs Tiger 4 gross $2; separate rank-Tie book proves half returns on main bets plus Tie win. Rebet/undo observed.

**Terminal equivalent:** Four stake rows, Dragon-first and Tiger-second public faces, arrival flashes, local shoe and aggregate settlement. No future-card totals are intentionally displayed during staged reveal.

**Open or differing:** Suited Tie winning overlap and Tiger win ordinary receipts absent; fractional half-return rounding, boundaries, full roads/shuffle/cut/history/settings/recovery open; aggregate-only settlement hides bet attribution.

**Next decisive validation:** Own suited-Tie winning book with Tie/main overlap and exact per-target return; stop bounded search if absent and retain open cases.

**Adaptations/unknowns:** Simplified roads, local shoe burn/cut, compressed timing; working/off and point contracts genuinely N/A.

Evidence and ownership: [case ledger](../../../games/dragon-tiger/coverage.json), [specification](../../../games/dragon-tiger/specs/terminal.md), [native owner](../../../src/dragon_tiger), [local issue](../../../.scratch/edge-suite/issues/10-dragon-tiger.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### Blackjack

**Own roster/variant:** Five seats × Main/Perfect Pairs/21+3 = 15 targets; ordinary center Main only.

**Verified ordinary slice:** Ordinary $1 center stake, KH/3H versus dealer QS/6S/3S, Stand, loss, balance $999 and controls restored. Cash Out $.50 is observed in opening state, not implemented.

**Terminal equivalent:** Five-seat keyboard book, chip badges, sequential opening cards, decision popup, dealer draw and per-hand result rows; persistent financial header currently invisible.

**Open or differing:** Cash-out execution/pricing missing; native header clips balance/active/returned/net. Other fourteen targets, main wins/push/natural, split/double/insurance, side categories, multi-seat correlation, caps/timeouts/shoe/peek/recovery open.

**Next decisive validation:** Fix and verify visible balance at both supported dimensions; then independently accept cash-out on public decision state and capture exact refund plus restored controls.

**Adaptations/unknowns:** Inferred split/aces/DAS policies and compressed timing; standard family evidence does not close Lightning decisions.

Evidence and ownership: [case ledger](../../../games/blackjack/coverage.json), [specification](../../../games/blackjack/specs/terminal.md), [native owner](../../../src/blackjack), [local issue](../../../.scratch/edge-suite/issues/06-blackjack.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

### American Roulette

**Own roster/variant:** 159 own source-mapped American targets; independent 0 and 00 and American Five; five targets placed ordinarily.

**Verified ordinary slice:** Own 00 loss, 0/17/Red mixed loss and Red/Black ordinary number-11 book gross $.20/net zero, fresh result and restored controls. Same CDN SHA as XXXtreme is independently correct.

**Terminal equivalent:** Independent American wheel/order and target map, shared keyboard grammar and result grid; local uniform 38-pocket RNG is a demonstration.

**Open or differing:** American Five, remaining 154 target placements/boundaries, winning double-zero topology, cap basis, racetrack/favorites/autoplay/speed/recovery open; inferred topology is not per-target ordinary proof.

**Next decisive validation:** Own accepted American Five plus 0/00 mixed book with ordinary winning settlement; validate exact mapper, target identity and cents independently from European/XXXtreme.

**Adaptations/unknowns:** Compressed wheel timing; local uniform RNG; reused source artifact has own mapper/config/receipts, not inherited closure.

Evidence and ownership: [case ledger](../../../games/american-roulette/coverage.json), [specification](../../../games/american-roulette/SPEC.md), [native owner](../../../src/american_roulette), [local issue](../../../.scratch/edge-suite/issues/09-american-roulette.md). Full per-variant states and raw/source hash identities are in [report.json](report.json).

## Craps: 1,325 cases in bounded behavioral groups

The source grouping is already explicit; it should drive the next work, rather than treating 1,325 rows as unrelated retries. Counts below reproduce the original group summary; verified tutorial rows never close normal gameplay. Exceptions remain in [games/craps/exceptions.json](../../../games/craps/exceptions.json).

| Group | Priority | Required | Verified rows | Remaining |
|---|---|---:|---:|---:|
| core-betting | P0 | 116 | 28 | 88 |
| core-round | P0 | 4 | 3 | 1 |
| persistent-contracts | P1 | 168 | 2 | 166 |
| attached-odds | P1 | 288 | 2 | 286 |
| working-and-settings | P1 | 101 | 3 | 98 |
| mixed-and-preview | P1 | 65 | 3 | 62 |
| outcome-matrix | P2 | 160 | 8 | 152 |
| amount-boundaries | P2 | 156 | 0 | 156 |
| journey-and-recovery | P2 | 16 | 0 | 16 |
| motion-and-accessibility | P2 | 10 | 0 | 10 |
| controls | P2 | 57 | 0 | 57 |
| isolated-tutorial | P3 | 184 | 28 | 156 |

Manual shooting remains Q-MANUAL: two failed actual drags, no successful fresh round. Do not consume core betting/settlement time with more unbounded gesture probing. Return only after core coverage, with one revised bounded attempt. Q-CANVAS requires the current scene rectangle and accepted per-target receipt; a hover/no-op click does not prove illegal phase. Q-ODDS metadata says attachments planned while later PassOdds attachment exists; reconcile chronology without treating its conflicting settlement as closed. Working/off must be measured against actual native toggle state and each wager family; preview sums and My Numbers projections are not settled payouts.

## Shared keyboard, spatial betting and motion boundary

Shared `b` context menus, `i` chip selection and global game/theme menus exist; multiple local wagers are supported where the rule model permits them. The expected journey is selection → accepted target/chip → debit → committed fresh round → only public card/dice/wheel/ball information → per-wager result/aggregate balance → restored controls. Bet-specific accepted amount, mandatory fees, point/parent identities and off/held states must survive this boundary. Current tests exercise useful subsets, not every control and mixed combination.

Craps now allocates field/CE more compactly and shows regional stakes, own-wager/contract information and attached odds; broad ordinary travel/odds-placement precision still needs verification. Baccarat/boosted/Dragon panels show placed amounts but lack finished per-bet attribution, and the shared boosted chip pulse highlights cards rather than its target. Individual card arrivals, dice roll/result, roulette wheel/ball, Dream continuation and distinct Mega reveal phases exist, but momentous impact/hold and crisp overlap/cancellation need a captured event timeline, not only a static settled frame. Compressed terminal timings are deliberate adaptations with incomplete animation-parity validation. Compact/wide captures and finite theme persistence pass; readability must also include persistent finances and per-target result cues.

Keep theme palettes, popups, chips, timing primitives and layout shared. Keep target eligibility, acceptance/cap behavior, fee allocation, payout, contract carry and actual variant probabilities game-specific. The terminal `TerminalGame` interface currently has no ordered round/accounting-event envelope for the approved future EDGE ledger/100-agent replay. That is AUD-020, explicitly deferred architecture work; no current EDGE ownership or distributions should be claimed. Synthetic boost/Mega probability models are unsuitable inputs for asserted Evolution house-edge calculations.

## Suggested implementation/validation order

1. Fix persistent Blackjack finances and Craps fixture/scenario identity admission, then re-admit the affected finite slices with visible-money assertions.
2. Close decisive ordinary core branches in parallel by independently owned game: Craps conflicting odds credit; Lightning Blackjack next-hand credit; XXXtreme boosted win; Dream retained multiplier round; Mega two-Mega/multiline. Carry each capture through its specification, native implementation and keyboard verifier before calling the branch complete.
3. Implement already observed divergences: Blackjack Cash Out after acceptance evidence; Baccarat clipped increments and coordinator; per-wager finished-book visibility; accepted-target chip animation. Use each game’s existing local issue and source ledger, not sibling inheritance.
4. Continue independent target/outcome/contract/boundary/control groups, retaining real N/A, bounded exceptions and failures. Validate normal-motion event maps, no future leaks and resize/theme/reduced-motion cancellation across each game.
5. Only after all eleven reference clients are faithful and verified, implement the approved round/accounting event envelope, house-edge mathematics/Monte Carlo, Papertrade/PaperRNG economics study, local 100-agent experiment and production adaptation in the agreed sequence. The current finite playable milestone does not satisfy that gate.

The audit artifacts are reproducible with `python games/validation/catalog-comparison/build_report.py` and `python games/validation/catalog-comparison/render_report.py`; they read existing evidence and regenerate only auditor-owned outputs. No fresh ordinary coverage, original case closure or production integration is created by regeneration.
