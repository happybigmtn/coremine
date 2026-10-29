# Lightning Blackjack: above-limit ordinary receipt integration review

The ordinary two-hand session proves **earn 2× on $1 eligibility → place two $1 chips → accept $1 LightningMain + $1 Main + $2 fee → Stand loss → clear carry and restore betting**. The retained standalone fixture accurately represents the spend hand. The new bounded two-round projection accurately includes the earning hand and changes quotes at the next deal without assigning a new carry between rounds. This review is offline evidence/source inspection; it does not claim execution of the new tests or admission of the changing candidate.

References: [ordinary capture report](lightning-partial-followup.md), [structured provenance](lightning-partial-followup.json), [prior full-qualified carry review](carry-handoff-test-plan.md), [independent eleven-game audit](report.md), and [local Lightning Blackjack issue](../../../.scratch/edge-suite/issues/07-lightning-blackjack.md). AUD-004 remains the parent finding; this is a narrow additional witness.

## Evidence identity and custody

| Artifact | SHA-256 |
| --- | --- |
| Private original `research/evidence/catalog-comparison/lightning-partial/ordinary-above-limit-mixed-loss-001.json` | `7b71f27e342cfef83d31f1376248ae062857300f1d5a426731ba9ac2157bc6e9` |
| Public standalone `games/lightning-blackjack/fixtures/ordinary-above-limit-mixed-loss-001.json` | `7b71f27e342cfef83d31f1376248ae062857300f1d5a426731ba9ac2157bc6e9` |
| New public continuous `games/lightning-blackjack/fixtures/ordinary-earned-two-mixed-loss-journey-001.json` | `e467fbae9bb31d771a4a0b988f95a0f3a08e0d571e53076773f6d2b98cd4c96f` |
| Private `lightning-partial/session-1/network.json` | `0bc95a3883d84f3596d60d3af8a6d470417ffa835f6677704597bd6bb93db6c1` |
| Actual independently retained CDN `lightning-partial/session-1/cdn/a626d25059f3adc0014f4128297db2a04729790d6c104541901df4a28f70f594.js` | `a626d25059f3adc0014f4128297db2a04729790d6c104541901df4a28f70f594` |

The public standalone spend file is byte-identical to the private original. The continuous projection retains the same spend values, changes its schema/version and identity, and adds one explicit preceding receipt plus sanitized provenance. The actual CDN manifest records HTTP200 and 1,060,195 bytes for `https://static.egcdn.com/frontend/evo/r2/js/rngblackja.lightning.b946f860.js`; retained bytes hash independently to the stated digest. This is actual iframe/CDN evidence, separate from an isolated payout-module inference.

The prior capture report records one fresh owned normal-motion browser session, two ordinary hands, 613 timestamped frames over 69.86 seconds, maximum observed frame gap 0.64 seconds, and no dropped network events. It preserves the companion driver's scene-specific canvas coordinates, per-chip readiness/debits, and restored-control snapshots. Installed REA6.2 governed the prior native capture; newer source documentation did not add installed coordinate/drag capability. This offline review reused those retained artifacts and opened no browser. Raw transport/session/account identifiers remain private.

## Exact ordinary handoff

All values below are cents. Receipt indices address the retained network `events` array.

| Boundary | Ordinary evidence | Required terminal result |
| --- | --- | --- |
| Earning placement | PlaceBets20; balance22=998.00; accepted Game24 `Main1, LightningFee1` | Initial100000; principal100 + fee100; balance99800; ordinary100, qualified0. |
| Earning public opening | Game24; player AC/6C; dealer2S followed by4H/7D/2D/KD | Soft17 and public dealer2; dealer hole identity stays private until its public reveal. |
| Earning quotes/carry | Game24 `nextMultipliers=[2,3,4,5,6,8]`, `multiplier=null, paidFee=null` | No incoming qualification; quotes become visible on this deal, with no future result exposure. |
| Earning decision/result | Stand32; balance34=1000.00; Resolved35 Main gross2, fee0 | Dealer bust25; gross200; fee-inclusive net0; final100000. Award actual2× and eligible100. |
| First spend chip | `r2-placed-chip1.json/png`, source visible balance998/TOTAL BET2 | Debit200; principal100, qualified100, ordinary0, fee100. |
| Second spend chip | `r2-placed-chip2.json/png`, balance996/TOTAL BET4; visible “Lightning limit reached” | Additional debit200; principal200, qualified100, ordinary100, fee200. Separate adjacent chip regions. |
| Fresh accepted spend | PlaceBets52; balance54=996.00; Game55 accepted `Main1, LightningMain1, LightningFee2` | Fresh round2 with the exact frozen book. Incoming2×/eligible100 is earned by round1. |
| Spend opening/quotes | Player2C/8D; dealerKC, later2H/3C/6H; Game55 quotes `[2,2,3,4,5,6]`, multiplier2/paidFee1 | Hard10, dealer up10; switch server-recorded quotes at deal, retain frozen qualified100 at2×. |
| Spend result | Stand60; balance62=996.00; Resolved63 all three returns0; multiplier/paidFee null | Dealer21; gross0; principal loss200 + fee loss200; net−400; final99600; next eligibility0, inactive carry represented locally as1×. |
| Restored betting | `r2-settled-ready.json`: PLACE YOUR BETS, TOTAL BET0, REBET | Active0; final finances unchanged; betting available after result motion. LAST allocation remains historical and clearly separate from a new wager. |

The source did not execute the next Rebet. Native repeat/undo after this result is a **local-only control check**, not another ordinary source journey. The source's three zero-return portions are separate accounting targets; a terminal principal settlement of−200 plus fee−200 is financially equivalent for this loss but must not erase visible qualified/ordinary allocation.

## Source and fixture review

The reviewed source is a moving root-owned increment, frozen here by content hashes rather than a claimed new Git/binary identity:

| Path | SHA-256 |
| --- | --- |
| `src/lightning_blackjack/app.rs` | `1be00982edc2f98a6d31cfe09966c0a2af7d4fd10f16dc9a132bdc0e63ab227a` |
| `src/lightning_blackjack/capture.rs` | `8fa291cae4d57186c43d11d420771047cd430811f083e57b796fee7fb5dcd47f` |
| `src/lightning_blackjack/rules.rs` | `15ebc05a5b058c8f1a812ba1549105ab9b000475b050d8e91eb6766448c2ec96` |
| `src/lightning_blackjack/ui.rs` | `08a5339aaa1fa41797443f6d7248cd28c5f268dd88461483eba518f53fc7fb0c` |
| `tests/lightning_blackjack.rs` | `0e40692e44a066b934ff9ea5a4f46fea1dca1fad7e05d0c1f1f4d35e5acde4cb` |
| Shared `src/blackjack/app.rs` | `d0bb5032aba6943daf567a490ebde92e24cf11149a5019b3dcdc45c1687e0032` |

[Fixture validation](../../../src/lightning_blackjack/capture.rs:46) now distinguishes standalone schema1 from schema2 with preceding rounds, rejects nested preceding projections and more than eight predecessors, validates each Stand receipt, and requires joined balance, multiplier, and eligible limit. [Replay construction](../../../src/lightning_blackjack/app.rs:57) concatenates finite recorded cards and initializes only the first hand's incoming state. [Deal admission](../../../src/lightning_blackjack/app.rs:140) requires each recorded principal/fee/carry/limit and changes to that round's recorded quote table; completed replay cannot fall through to new randomness.

The precise card stream is `AC,2S,6C,4H,7D,2D,KD,2C,KC,8D,2H,3C,6H`. The producer's null incoming carry, quotes `[2,3,4,5,6,8]`, soft17 outcome, gross200 and next2×/100 exactly match events24/35. Spend quote values must not be cloned from the producer.

[Placement](../../../src/lightning_blackjack/app.rs:91) independently debits principal and equal fee and caps accumulated qualification at prior eligibility. [Once-per-round settlement](../../../src/lightning_blackjack/rules.rs:48) retains frozen allocation/multiplier, deducts fee exactly once from net, and resets future carry after this loss. The positive mixed/natural/split/double allocation formulas remain hypotheses; this all-zero loss does not verify them.

[Adjacent allocation presentation](../../../src/lightning_blackjack/ui.rs:291) now uses distinct Qualified and Ordinary regions. During a committed/result hand it uses `round_multiplier`, not the newly awarded/reset future carry. LAST labels prevent a consumed2× chip from being mistaken for current1× eligibility after loss. The exact fee and total remain visible alongside the limit notice at64×22. [Placement effects](../../../src/lightning_blackjack/app.rs:115) apply a220ms fade only to regions receiving additional principal and disable it in reduced motion. This is a deliberate terminal animation translation; its source/native timing equivalence is not claimed.

The new named test `ordinary_two_round_keyboard_journey_earns_carry_then_separates_each_chip_and_loss` statically exercises64×22/132×40 and both motion settings: menu highlighting before debit, earned carry, first/second chip receipts, held-repeat rejection, adjacent regions, effect completion/resize cleanup, frozen LAST2× versus future1×, fee-inclusive loss, no duplicate credit, local repeat/undo and bounded replay stop. `captured_journey_rejects_broken_money_and_carry_handoffs` checks bad multiplier/limit/balance joins. Neither test was executed by this reviewer. Root applied the suggested finite motion-loop guard: at most32 ticks of550ms, followed by an asserted restored state. The initial hidden-player check now uses the empty public-card projection rather than a raw-rank text search.

## Consumption hazards and decisive native process checks

1. Standalone spend replay starts with the aggregate$2 denomination selected. For the exact ordinary two-chip journey select `i → 1 → Enter` first, then `b → m → Enter`, then a distinct Enter. The continuous projection starts with the producer's$1 denomination and retains it for both spend additions.
2. Standalone fixture validation internally uses one aggregate placement. It proves the final book arithmetic, not the two additions or continuous earned handoff. Only the new exact keyboard journey can establish those transitions.
3. During card/result motion, Space, Enter and Esc invoke deliberate animation skip. Baseline captures must wait for decision/betting readiness; probing those keys changes timing. Readiness requires restored controls as well as final balance because financial settlement precedes the end of the1200ms terminal result motion.
4. Normal-motion effects need a render before placement to register region rectangles. Retain time-separated colored frames at placement start and after220ms; zero-duration text assertions alone cannot establish crisp animation or cleanup.
5. Parser validation is a local semantic consistency check. It neither authenticates upstream receipts nor proves unknown payout policy or quote probabilities. Keep exact fixture/source digests and receipt mapping in the owning evidence binder; schema2 must not be used to synthesize unobserved predecessor outcomes.

For a normal-motion process scenario, begin with$1 `b,m,Enter`, inspect998.00/ordinary1.00/fee1.00, deal once, wait for soft17/public dealer2, then `s`. Inspect dealer public draws6→13→15→25, gross2.00/net0, earned2×/eligible1.00, then restored controls. Place the next first$1 chip through `b,m,Enter`; inspect998.00/qualified1.00 at2×/ordinary0/fee1.00. A distinct Enter must yield996.00/qualified1.00/ordinary1.00/fee2.00/total4.00/limit notice. Deal once, wait for hard10/public dealer10 with hole still hidden, then `s`; inspect dealer12→15→21 before final credit boundary, gross0/net−4.00/balance996.00, future carry1×/eligible0, historical LAST Qualified1.00 at2× + LAST Ordinary1.00, and restored betting. Quit after a stable final frame. Run separate local repeat/undo assertions only if labelled accordingly.

Shared terminal clock lower bounds are1820ms from deal to offered Stand; after Stand the producer needs five550ms dealer steps to financial settlement and another1200ms to restoration, while the spend needs four550ms steps plus1200ms restoration. These are terminal implementation gates, not source camera measurements. Real process scheduling should allow modest frame slack and verify states. A single large unit tick cannot substitute for consecutive dealer steps because each draw resets its animation clock. Reduced-motion validation belongs in a separate scenario.

## Scoped ledger mapping and completion

| Stable existing ID | Justified ordinary claim | Native completion requirement |
| --- | --- | --- |
| `lbj.lightning.carry.score17` | This soft17 Stand win earns quoted2×. | New exact producer test and public rendered outcome; not all≤17 scores. |
| `lbj.lightning.carry.quote-arrival` | Game24/55 carry independent six-entry quotes; next deal uses fresh quotes. | No pre-arrival quotes/results; public quote change in the continuous replay. |
| `lbj.lightning.carry.next-limit` | The existing original6× witness gains independent2×/100 evidence. | Preserve old evidence and append provenance; do not count this as another stable case. |
| `lbj.lightning.carry.stake-above-limit` | Two100 additions above100 eligibility debit400 and cap qualified principal100. | Exact two edits and both spatial chip regions in compact/wide native captures. |
| `lbj.lightning.carry.mixed-main-and-lightning` | Accepted Main100/LightningMain100/fee200 and all-zero loss. | Narrow to this mixed loss and separate regions; positive mixed outcomes remain open. |
| `lbj.lightning.carry.multiplied-loss` | Carried2× on qualified100 produces gross0 for this hard10 Stand loss. | Frozen spent2×, final net−400, no duplicate settlement. |
| `lbj.lightning.carry.loss-reset` | Resolved63 has null carry/paidFee and betting restored. | Future carry inactive/eligible0 distinct from LAST2× allocation. |
| `lbj.journeys.user.two-round-carry` | One real owned session earns then spends without synthetic restore. | New bounded continuous replay and exact keyboard process admission. |
| `lbj.journeys.user.two-round-loss-reset` | That spend hand loses and restores controls. | Same continuous process through stable result/restoration. |

The owning ledger was read but not edited: at review it retained one unique admitted ordinary journey and11 bound behaviors; the additional case rows above were largely open. One two-hand source session is one additional journey, not two independent fresh journeys. Root should bind only these scoped facts and calculate unique stable row counts through the owning generator.

Capture is complete for this ordinary chain. Specification is an evidence-linked scoped addendum. Earlier single-spend keyboard captures passed32 focused semantic checks on historical binary `1d25241be80c93a2dc9f77936a9a5bb0e660655e4f23c44d1415f044bad49e21`; they do not admit the changing new source or continuous handoff. New source/UI/test inspection is complete, with focused execution, colored process frames and packaged/PTY admission pending root's retained results. Engine/economics/onchain integration remains deferred.

Mixed winning/natural/push settlements, arbitrary fractions/rounding, split/double/insurance, carry cancellation/reload, source Rebet execution, server quote distributions/house edge, and exact camera/animation parity remain unresolved. No browser, Cargo, source, ledger or Git mutation was performed by this reviewer; only this owned report was written.

## Final source and retained process review: qualified-color correction

This section supersedes the earlier pending-execution status for the **focused source/tests and four journey processes only**. It preserves the initial comparison above. The broader52-process/index/PTY admission was still in progress when this section was written; no full campaign completion is inferred from these four passing journeys.

The actual final `target/debug/evolution-terminal` independently hashes to **`9a3ad7c4d4f1e859f717cf90f60aa952286504bdf70652ce91992a9e20461597`**. All171 entries in retained `research/evidence/terminal/lightning-partial-journey-v1/inputs-before.json` match current file bytes and the candidate's file map. The guard file SHA is `2b9ac6e0e8b55bf22f3791ce16b5f89f5cb87a85589c299e7f41baf609bd0339`; independently reproducing the owning sorted-JSON digest gives **`8a3c5fc52995c08371f6b312a86c8d574b7dde9eaea0a5bf18b38a062e05fd3e`**. Root's retained command metadata records successful full Cargo test, Clippy with warnings denied, and build. Independently checked log digests match metadata; the test log contains155 passing tests, no failures, including10 Lightning Blackjack tests and both new named journey/continuity tests. This reviewer ran no Cargo command.

| Final reviewed surface | SHA-256 |
| --- | --- |
| App | `1be00982edc2f98a6d31cfe09966c0a2af7d4fd10f16dc9a132bdc0e63ab227a` |
| Capture schema | `8fa291cae4d57186c43d11d420771047cd430811f083e57b796fee7fb5dcd47f` |
| Rules | `15ebc05a5b058c8f1a812ba1549105ab9b000475b050d8e91eb6766448c2ec96` |
| UI | `441ff371cc3ef28d93b83ad87fb3ec9f29fd8efee49e926c8ead99af1142aa4d` |
| Lightning Blackjack tests | `66d0ca35962617f5fe41085418d31561bdf16c66f7444c57fab3af63f893563c` |
| `scripts/bind-lightning-partial.py` | `4efefb4bcba22342bdbfbc1465adb423bea7df5a207eabfeaa38f7583503de5f` |
| Owning coverage JSON | `d96467ec3cacb7fdd3d50636422e7e0efe1e0613acbff30ce33db3c41eefc81d` |
| Public projections | `11bec6e0a03d239a68560406aaad041e70990a9f48af773c36347b381a339fac` |

Both standalone and joined fixture hashes remain exactly as recorded above. No predecessor quotes or cards were replaced. App still initializes only the first round's carry, then lets actual preceding settlement earn2×/100; at each admitted deal it validates the current recorded stake/fee/carry/eligibility and selects that round's recorded quotes. The spend therefore switches `[2,3,4,5,6,8]` to `[2,2,3,4,5,6]` at round2 admission without assigning carry between rounds. The finite replay stops after the second recorded hand.

The [independent presentation review](lightning-partial-presentation-review.md) preserved two meaningful earlier failures. First, normal-motion input schedules attempted second-book betting before restoration, leaving only one accepted chip and refusing the wrong-book deal; process exit0 did not establish successful coverage. The earlier records remain under `before-normal-readiness-fix/`. Second, the historical **d585219d…** candidate passed text/accounting checks but left Qualified WHITE throughout its alleged arrival: `.style(Style::default().bg(FELT))` replaced the foreground set by `text`. Those52 prior candidate records remain under `before-qualified-color-fix/`. The initial raw-rank `AC` whole-screen test assertion failure also remains documented in `initial-test-failure.md`; it matched BLACKJACK in the title and was corrected to the typed empty public-player projection.

Final UI explicitly sets foreground and background together. Qualified base is semantic GOLD; ordinary base is WHITE; empty portions are MUTED. App routes WHITE→GOLD only to a newly accepted qualified portion and GOLD→WHITE only to a newly accepted ordinary portion, with220ms expiry. The new per-cell unit assertions inspect the actual `●` foreground at the first placement, after expiry, and during ordinary-only addition, separately for normal/reduced motion. They also ensure the qualified portion is not recolored by the second ordinary addition. Effect-manager running state alone is no longer the visual assertion.

Independent inspection of the final **serialized xterm states**, in addition to normalized text, confirms the real terminal color transition:

| Final retained journey artifact under `lightning-partial-journey-v1/` | SHA-256 | Rendered frames |
| --- | --- | ---: |
| `native-lbj-partial-journey-64-normal.json` | `3a1606ee913563a9a1b576c0f2ab50092b1b1e80b4b8416aef6d5385a6bc1f72` |608|
| `native-lbj-partial-journey-64-reduced.json` | `873332ce94e4131cf947ad3c052abeab1367ad91115e5077211177dbed2d5cd3` |608|
| `native-lbj-partial-journey-132-normal.json` | `492b88bab1e25994650ca110f46fb85c665a50178214ee7f6ea70587b92313eb` |656|
| `native-lbj-partial-journey-132-reduced.json` | `88783a3d923033224a17b6f27995b714f809d004ad4acc14c186f02a397c3af3` |572|

All four exit0 without truncation and contain2,444 rendered frames. At64×22 the qualified `●` is(x10,y17), ordinary(x41,y17); at132×40 they are(x10,y35)/(x75,y35). In normal64 frames the qualified foreground progresses `#e4dbc1`→`#dab871` across9700–9910ms; normal132 reaches the same GOLD by9910ms. The later ordinary arrival progresses to WHITE`#ebe6d6` by10410ms(compact)/10450ms(wide), while qualified remains GOLD. Reduced captures retain stable GOLD qualified and WHITE ordinary without those fades. These passive retained-frame observations verify the corrected terminal cue; they do not establish browser interpolation/camera equivalence.

The same four captures show earned2×/eligible1.00 with balance1000.00 before the next purchase; first qualified chip998.00/active2.00; second ordinary chip996.00/active4.00; final996.00/active0/net−4.00 with future1×/eligible0 and LAST Qualified1.00@2× plus LAST Ordinary1.00. The19000ms repeat/undo follow-on remains local-only. Historical returned/net labels can remain visible during a new book without a LAST prefix; this disclosed presentation limitation does not alter balance or the explicitly historical allocation strip.

The owning binder's explicit allowlist closes **exactly five additional stable IDs**: `score17`, `stake-above-limit`, `mixed-main-and-lightning`, `multiplied-loss`, `loss-reset` under `lbj.lightning.carry`. The ledger has96 unique IDs,16 verified and80 open, representing prior11 plus these5. It links the actual independently captured CDN SHA, unchanged standalone fixture hash, exact joined fixture and named native test, with packaged admission separately bound. It records one new scoped two-round journey and five integrated fixture files; those are different measures and must not be added as case counts. General two-round journey IDs and quote-arrival remain open, avoiding a broad completion claim.

The requirement scope and projection limits explicitly leave **mixed positive/natural/push/split/double/fractional-rounding policies unqualified**. Existing local formulas and the UI's generic `split/double fee0` hint do not supply missing ordinary authority. Captured mixed loss and soft17 carry can be admitted without changing those boundaries. Source Rebet/reload/cancellation, winning reveal beams, server quote distribution/house edge, exact source animation cadence, and engine/economics/onchain integration remain open or deferred. Final source review and this four-process visual/accounting slice are complete; broader campaign admission remains a separate completion state.

### Final packaged-admission addendum

The owner subsequently completed the broader campaign on the same9a3ad7c4… binary and unchanged171 inputs. Independent offline inspection of [the resulting index](../index.json), SHA`1d2695360d1a923b056733da25338d6ca79dbf84c6f798651afcc529b842b6af`, confirms155 named tests,52 installed-REA process scenarios,246 indexed semantic checks marked passing,48 independent PTY cleanup cases, and passing fresh-process Retro theme persistence. All52 retained process files independently match indexed SHA/actual exit0/no-truncation/rendered-frame counts. The PTY artifact matches its indexed hash and binds the same exact binary. These are final candidate admission results, distinct from complete eleven-game behavioral parity; this review independently inspected all four new journey color/accounting captures, not every semantic predicate in the remaining48 scenarios. The earlier failure records and the scoped open-policy boundaries above remain in force.
