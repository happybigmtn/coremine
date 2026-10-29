# Baccarat clipped preview and submission — implementation guidance

Read-only source review,2026-10-13. Root owns implementation, Cargo and Git. This plan uses the actual loaded `61bd…` game bundle **and its separately captured `6de9…` shared dependency**, current native source and existing witnesses. It supplies source-derived local behavior, not new ordinary settlement evidence. AUD-008 remains capture-partial: the first aged preview campaign did not submit, and the later bounded followup obtained no confirmed stake.

## Recommended bounded change

Keep `Bet`, `Table`, one selected-shoe `App::start_deal`, the shared keyboard menu, cards and receipt renderer. Add a supplied **per-shoe betting policy**, a pure **placement quote**, and a pure **submission projection**. Apply accepted cents once to the existing preview wallet/book. Before starting a paid hand, commit the projected submitted book and refund removed preview cents exactly once. Save the original pre-filter preview separately for repeat; completed rows and `last_stakes` used for settlement must describe only the submitted book.

Do not add a paid twelve-shoe coordinator. There is no new ordinary cap-settlement fixture to load; existing schema1 supports only the original Player witness. Source-derived tests/configuration helpers must be labeled synthetic or static, not coerced into that capture schema.

## Exact reference validation order

The base processor `orderValidators` (game bundle around410700) is:

| Order | Validator | Relevant behavior |
| --- | --- | --- |
|1|BalanceTooLowBet|Fatal only when existing stake on the requested spot is0 and its nominal minimum exceeds available wallet. It does not inspect the requested amount. A chip move has an additional bypass.|
|2|BettingTime|Fatal when betting closed.|
|3|BettingRestriction|Optional low-risk opposite Player/Banker restriction; not established as enabled in the captured configuration.|
|4|MinTableValueBet|Warning without replacement if configured nonzero whole-table minimum is unmet.|
|5|MaxTableValueBet|Remaining-room truncation when configured nonzero whole-table cap is exceeded; full cap is Fatal.|
|6|MoveBetCoefficientReduction|For moves away from main spots, validates dependent side spots against the resulting combined mains. Native dependent-removal policy can remain an explicit adaptation.|
|7|BetCoefficientReduction|Per configured side spot; combined main is **Player+Banker+Tie**. No main is Fatal. Positive remaining cap room clips the increment with a Warning; an exactly full cap is Fatal.|
|8|MaxBetSpotValueBet|Clips to the remaining configured spot maximum. Exactly/full-over maximum is Fatal. `allowTruncateBet` is true for this processor.|
|9|MinBetSpotValueBet|Warning without replacement when **existing spot stake + candidate increment** is below nominal minimum. It does not reject the placement.|
|10|NotEnoughMoneyBet|Fatal when available wallet is less than the current effective increment; never clips to wallet.|
|11|CanPlaceBetOnlyOnAvailableSpot|Fatal for unavailable targets. Availability must come from enabled/configured spot policy in addition to commission mode.|

The loop passes each validator `bet: n || h`, where `h` is the original requested amount and `n` the replacement candidate. Every error invokes the callback first. Fatal returns undefined; a replacement below0 returns undefined; other replacement values change `n`. A warning without replacement keeps `n`. This ordering matters: a requested100c Perfect Pair can clip to50c and pass a50c available wallet, while a new Player spot with only75c wallet fails its nominal100c min-balance gate even if its requested chip is50c.

Ordinary placement is `placeChip` at407476 onward. Any **defined** returned increment is added to the old spot stake; the total book is reserved once, a single old-book history entry is appended, and the effective increment is used for chip/log feedback. Thus nominal-minimum warning previews are allowed. The current native assertion that a Player50c request must always fail differs from this static source.

### Rounding is truncation, with a floating-point stabilizer

The game validator calls `u.ur`; the actual definition is in captured shared bundle `6de9ab…`, **module3192 at character1560857**, not the unrelated similarly numbered module found by a first textual occurrence search. Its default precision is2:

```text
x = Number(value); if zero or NaN return0
q = 10 ** (precision <0 ?2 : min(precision,2))
x = Math.round(100000 * x * q) /100000
return x <0 ? Math.ceil(x)/q : Math.floor(x)/q
```

Positive amounts truncate toward zero at cents; negative amounts also truncate toward zero. Literal source calculations: dollar0.605→0.60;0.015→0.01;−0.605→−0.60;0.5999999999999999→0.60 after stabilization. Decimal multiplication uses shared module21214 `J0.multiply` to preserve decimal precision before this money truncation. Adding a accepted increment to a spot uses game module15881 `eS`, `Math.round(value*100)/100`; with integer-cent operands this does not change the sum.

For the observed rational coefficients0.5 and0.2 and integer-cent books, compute raw cap and remaining room with checked rational arithmetic. Positive remaining-room cents truncate by integer division; negative trimming magnitude also truncates toward zero. Compare **against the raw rational cap**, not merely its rounded-down cent cap, when deciding exactly-full Fatal versus Warning. Arbitrary supplied decimal coefficients require an explicit supported rational representation; do not silently approximate.

**Fractional residual edge:** raw remaining room below one cent truncates the increment to0, but the loop's `n || h` makes later validators see the original request. `placeChip` accepts defined0 and can create history/sound. A later max validator can even overwrite that zero candidate. This is static source behavior, not an ordinary witness. A zero-effective no-op without debit/history/FX is a sensible deliberate native adaptation; do not describe it as exact reference parity. Keep fractional-residual branch coverage open unless reproducing and separately validating that exact pipeline. Common60c/50c examples do not require this edge.

## Supplied policy instead of the312-card heuristic

Current native `Bet::limits`, `Bet::constrained`, `Table::eligibility` and `remove` encode fresh constants and a `cards_dealt>=312` reduction. The source does not derive a312-card threshold. `Oi.coefficientReductions` around193849 reads `tablesConfigs.currentTableConfig`; `Ti.getBetSpotLimit` around194700 reads the current shoe's supplied limits. Game results/shuffles supply `nextBetLimits` and `nextCoefficientReductions`, applied after the public result flow. Use typed per-shoe maps:

- `BTreeMap<Bet, SpotLimits{min_cents,max_cents}>` plus enabled targets;
- `BTreeMap<Bet, Coefficient{numerator,denominator}>`, coefficient0/missing meaning no coefficient validator;
- optional whole-table limits only from actual supplied/raw configuration; the captured per-shoe `tableBetLimits` null values do not invent a global cap;
- commission mode independently determines SuperSix availability; a coefficient key alone does not enable it.

Use captured fresh defaults explicitly, an independently supplied aged policy helper for static tests, and preserve the dynamic-update gap. A51/cards149 in the latest failed capture still has PerfectPair coefficient0.5; A67/cards72 in the earlier preview has0.2 for all side spots. Neither count proves the server threshold. The policy is Baccarat-only; Lightning/Golden Wealth must retain their separate rules.

## Submission is one ordered projection, not placement again

`currentValidBets` at413441 copies the preview. It sorts main spots first (module31696 priority2 for Player/Banker/Tie,1 for sides), retaining insertion order within equal priority. It validates each existing nonzero target with **increment0**, using the progressively edited copy.

The callback applies errors to the copy:

- a truthy `resultBet` changes old stake to `old - abs(resultBet)`;
- no/zero `resultBet` deletes the target;
- no error leaves it unchanged;
- a false/zero returned candidate does **not** overwrite the old stake after the callback.

For existing60c PlayerPair with combined mains300c/coefficient0.2, coefficient validation passes at its exact cap, then minimum100c emits a no-replacement Warning: delete the60c spot. For existing100c PlayerPair with new raw cap60c, coefficient returns−40c: the callback first trims100→60, then the loop stops on a negative replacement **before the minimum validator**. This is a single-pass projection and can retain a newly trimmed below-minimum edge after a configuration change. A stricter second sweep would be an adaptation, not a literal reconstruction.

The DEAL enable guard around448300 checks `hasValidBets` on a copy. If every preview spot is removed, DEAL is disabled; the preview remains available to undo/clear. It does not start a zero-book paid hand and does not automatically refund just because the projection is empty. `processBetsToSend` at411327 applies the valid copy only when a deal actually starts, replaces the reservation with its total, adds the old preview to history and serializes only surviving spots.

Native integration points:

1. `Table::quote_place(bet,requested)` returns effective cents plus typed warnings or a fatal reason, without mutation. `eligibility`/menu availability should use this same quote, so a positive clipped acceptance remains selectable. `App::place` records undo only for a real accepted mutation and prints **effective** cents/warning; after failure no wallet/history/FX changes.
2. `Table::project_submission()` returns submitted book, rejected/trimmed rows, total refund and source-derived warning metadata, without consuming RNG or changing receipts. Preview and submitted amounts must reconcile against one wallet.
3. `App::start_deal` first checks busy/replay contract and a nonempty projected book. All failure/replay-exhausted paths leave book, wallet, prior receipt, RNG and replay cursor unchanged. Once valid, save pre-filter repeat identity, commit projection/refund, then obtain the next hand and freeze the submitted book for settlement. Existing `sync_balance` propagates one wallet value; never credit each table separately.
4. `Table::settle` builds receipt rows from the submitted stakes only. The completed receipt remains immutable across new previews and table switches. Refund of a removed preview is not round gross or net; report it as a pre-deal refund.

`CaptureFixture` remains schema1/player-only unless a separately justified schema extension is written. Do not pass synthetic mixed books through the existing normal-demo validator. The exact ordinary Player fixture should remain byte-identical and backward compatible.

## Repeat, double and undo details

**Repeat:** reference enablement requires betting open, no animation, **history.length==0**, a prior repeat book, and wallet sufficient for the **entire original repeat total**. It is not “top up the existing book.” `getRepeatableBets` starts an empty result, sorts mains before sides, validates each original stake against the progressively accepted book, skips rejected targets and stores accepted/clipped targets. It updates the book/history incrementally; final repeat replaces the book, sets history to `[{}]`, and reserves final total once. The full-original-wallet gate can refuse a repeat even when a smaller clipped result would be affordable.

Crucially `CH` at210168 stores `lastBets` **before** submission filtering. `lastBetsForCurrentTable`/reopen at535861 supplies that original preview as repeat. Current native `Table::last_stakes` is populated only at settlement and therefore describes the submitted book. Add `last_preview` or a separately named repeat book, preserving `last_stakes`/receipt semantics. A below-minimum preview removed from the submitted round can reappear as a warning preview on repeat, then be filtered again on the next submission.

**Double:** its enable gate computes each spot's potential increment `min(existing,configured_max-existing)`; requires the sum affordable, at least one target below its max, and no whole-table max violation. This gate does not include coefficient clipping. Execution clones the old book and one shared history entry, sorts mains before sides, validates each old stake as its requested increment against the progressively updated book, skips rejected targets while retaining their old stakes, and accepts other/clipped increments. It reserves final book total once and has one logical undo snapshot. Wallet availability is not decremented between the individual reference validations; the aggregate enable gate protects it. Retain a checked aggregate budget in the native typed implementation. Native `add_book` currently rolls everything back on any rejection; this is an explicit difference to replace, not verified ordinary parity.

**Undo:** reference pops a full prior book and re-reserves its whole total; it does not invert the requested chip. A60c effective increment must undo60c. `undoAll` clears book **and history** and reserves0. Current native `clear` remains undoable; retaining that is an explicit keyboard-native adaptation. The dependent-main removal guard and pending book preservation across table switches are likewise separate adaptations; do not expand scope by inventing movement or a paid coordinator.

Native `BTreeMap` iteration has deterministic enum order; reference equal-priority sorting preserves insertion order. Main-before-side is necessary. With multiple sides sharing a constrained wallet or partial double, insertion-order preservation may matter; retain a typed insertion-order vector if reproducing those branches, otherwise document that edge.

## Meaningful verification oracles

These are **source-derived/synthetic checks** unless separately bound to a captured receipt. They check financial identities and observable behavior, not a duplicated validator implementation.

| Scenario | Literal oracle |
| --- | --- |
|Aged300c mains, request100c PlayerPair,0.2 policy|effective preview60c, active360c, wallet99640c; minimum Warning; exact-cap second request changes nothing. Undo restores active300c/wallet99700c.|
|Submit that same book with valid mains|PlayerPair removed; pre-deal refund60c; submitted mains300c; wallet99700c before result. No receipt row or net includes rejected60c.|
|Aged300c mains, request100c PerfectPair,min50c|effective60c; projection retains60c; submitted active360c. This verifies local math, not an ordinary win/loss branch.|
|Fresh100c mains, request100c PerfectPair,0.5 policy|effective50c, warning; available wallet50c suffices after clipping. With wallet49c and empty PerfectPair spot, nominal50c min-balance Fatal leaves everything unchanged.|
|Player50c preview, adequate wallet|active50c/wallet99950c, minimum Warning. Empty submission projection disables paid DEAL; no RNG/round/replay movement and no implicit refund; clear refunds50c.|
|Spot maximum150c, existingPlayer100c/request100c|effective50c; active150c; menu allows positive room. At exactly max, no mutation/undo/FX.|
|Raw policy change: PlayerPair100c, main300c,cap60c|one-pass projection trims to60c through negative−40c replacement. Explicitly distinguish this static edge from the already-at-cap60c minimum-removal case.|
|Double mains200c and cappedPerfectPair100c with enough wallet|main becomes400c then PerfectPair becomes200c under0.5 policy; one undo restores original300c book and wallet. Main-before-side must be exercised.|
|Partial double: Player100c already atmax100c, Banker100c belowmax, PerfectPair100c capped against combined200c|Player retained100c, Banker200c, PerfectPair clipped to150c after mains advance; final450c book. One undo restores original300c book.|
|Repeat after filtered PlayerPair preview|stored repeat source remains mains300c+PlayerPair60c; receipt/submitted last book remains mains300c. Repeat restores warned360c preview, next submission filters/refunds60c again.|
|Failed/empty/replay-exhausted DEAL after prior receipt|prior rows/meta, wallet/book, round number, next-card sequence and replay-used identity unchanged.|
|Keyboard wide132x40 / compact64x22|b→mnemonic→Enter reports effective stake and warning; receipt sums submitted principals only; next preview never changes LAST-round amounts.|

Retain original captured Player replay and named tests. Update `side_constraints_limits_and_failed_batch_are_atomic` because its Player50c rejection and atomic double expectations are native adaptations being changed; do not simply delete the financial invariants. Add cap/menu/undo/submission/receipt assertions through `App`/host and direct pure policy tests. Actual runtime tests, Clippy, build and packaged process evidence are root-owned and pending this change.

## Exact reviewed bindings

All offsets above are **character** offsets in retained bytes, not dynamic execution coverage. Current native file hashes bind this review before root edits:

| File | SHA256 |
| --- | --- |
|actual game `ordinary-roster-mixed-v1/cdn/61bd…js`|`61bd704692d9676293532420b9bef9dfd7f826cbade8317ff7614475f8fc9f59`|
|actual shared `ordinary-roster-mixed-v1/cdn/6de9…js`|`6de9ab8cb7082d88b3ad950aa2de7151d364a9b7e7c68f56b7e359195bc42f3a`|
|`src/baccarat/rules.rs`|`711f6a24e9895d52fc102a5d6b3db51be23437d589ff83399bbe8c2ef751e45e`|
|`src/baccarat/app.rs`|`9404b5351f994b0d22ee7fd7cdf79af447f41e079c1cabe257a9306995f71572`|
|`src/baccarat/capture.rs`|`ee475b466b62c76f2b452324d8165650a4009c343a89387d30284448efc73c10`|
|`src/baccarat/ui.rs`|`08051b28dfd833685a502cf1ae754b9120ada83b3141ba6ada421de1d9712257`|
|`tests/baccarat.rs`|`cc15afbc52326f9c8d1e7fb9bb5c5548e989d20a9bca1524d4227357b6235215`|

Capture remains partial; the specification now has deeper static implementation guidance; native verification of this change has not been run by this reviewer; economics/PaperRNG/onchain integration remains deferred.
