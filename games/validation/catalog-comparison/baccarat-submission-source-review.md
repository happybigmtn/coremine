# Baccarat submission source review

Independent read-only review,2026-10-13. Scope: the new supplied policy, clipped reservations, pure submission projection, pre-filter repeat and partial double in standard Baccarat. Actual source authority is the retained game bundle `61bd…` and captured shared dependency `6de9…`, interpreted in [the implementation plan](baccarat-submission-implementation-plan.md). No browser, Cargo, Git, source or ledger changes were performed by this reviewer.

**Result:** no remaining blocking financial or privacy defect found in the reviewed supported positive-limit/0.5-or0.2-policy paths. A concrete free-hand repeat regression was found during review, sent to root, then independently confirmed fixed in source with a dedicated regression. This is a source review; it does not establish ordinary cap settlement, whole-suite admission or packaged validation.

## Findings and disposition

| Finding | Initial concrete consequence | Current source disposition |
| --- | --- | --- |
|Free completion erased paid repeat book|Paid filtered preview360c → free hand with empty stakes → `last_preview={}` → repeat unavailable. Reference `lastBets` is saved by paid deal and survives free hands.|Resolved: `Table::settle` now overwrites fallback `last_preview` only when `!submitted && !stakes.is_empty()`. Named test `free_hand_preserves_paid_prefilter_repeat_book_and_zero_wager_receipt` asserts the removed60c Pair remains repeatable through the zero-wager free receipt; repeat/undo preserve free receipt and wallet.|
|Old submission summary survived new edits|Successful repeat/double/undo/clear/removal could display the previous `Deal3.60→3.00/refund0.60` next to a changed pending book.|Resolved in source: successful r/d/u/x/Backspace clear the App submission summary; place/free/new-deal already reset it. Prior completed receipt remains independent. No packaged frame assertion was run by this reviewer.|

Root reports21 focused Baccarat tests passing. I read their assertions; I did not execute or independently attest those runs. Initial superseded atomic-batch assertions failed during development and must remain distinguished from current focused results and later candidate admission.

## Financial and lifecycle checks

**Clipped placement.** `Table::quote` reads the supplied spot limits and per-target coefficient, checks a new empty spot's nominal minimum against available wallet first, clips coefficient room before spot maximum, records a nominal-minimum warning, then tests the **effective** increment against wallet. `App::place` uses effective cents in message and debit, and records no edit or chip FX on a rejected quote. Observed300c mains/aged0.2 produces a source-derived60c Pair preview: wallet99640c/active360c. A repeated capped attempt is a no-op; undo restores wallet99700c/active300c. The pure quote is shared with menu enablement, so a positive clipped acceptance is selectable.

**Fractional negative trimming.** Placement truncates positive remaining room; submission truncates the negative rejected portion toward zero. For old PerfectPair60c with mains121c and new0.2 coefficient, raw cap24.2c gives rejected35.8c→35c, retained**25c**, not24c. The implementation uses checked rational numerator and i128 comparison, then truncates the rejected magnitude. It returns immediately after that coefficient reduction, preserving the source's single-pass behavior before the minimum validator. The named quote/projection test asserts retained25c and confirms probing did not mutate the original181c preview. Spot-max reduction also stops before minimum as the original negative replacement does.

**Pure projection and empty book.** `submission_projection` clones the table, works on main-first `Bet::ALL`, and returns changes/totals/refund without touching wallet, cards, prior completed receipt or last preview. `submit` rejects a zero surviving book before mutation. `App::start_deal` checks replay compatibility/exhaustion before submit; it obtains random/captured cards and changes replay-used state only after a successful submit. A below-minimum Player50c-only book remains wallet99950c/active50c when paid DEAL is refused. The named empty-projection test compares the next actual typed hand against an untouched clone, rather than asserting only an RNG counter.

**Submission accounting.** A valid surviving book commits the projected changes, credits only the removed/trimmed preview amount, and saves raw pre-filter stakes to `last_preview`. Example300c mains+60c Pair: refund60c; submitted300c; pre-result wallet99700c. The synthetic result literal is Player0/Banker195/Tie0: final wallet99895c, receipt principal300c/net−105c; the rejected60c is absent from receipt rows and net. `last_stakes` is the settled submitted book; `last_preview` still contains60c Pair for repeat. Completed result rows/meta remain stable while preview/undo change.

**Double original wallet and order.** Enum/BTreeMap order puts Player/Banker/Tie before sides. The aggregate pre-gate sums each target's possible spot-max increment and requires that whole potential amount affordable. Each candidate quote sees the original available wallet, while accepted main amounts update the candidate book and hence later side caps; there is no unintended wallet decrement between per-target validation. It commits the final added total once and records one logical snapshot. The partial-double literal—Player100c at max, Banker100c, PerfectPair100c—ends Player100/Banker200/PerfectPair150, total450c; one undo restores300c and its wallet.

**Repeat original wallet and identity.** `last_preview` provides the pre-filter book; the full original repeat total is required before any clipping. Candidate book starts empty and is built main-first, skipping rejected targets, with original wallet availability seen by all quotes. App's history gate prevents replacing an actively edited book in the normal selected-table flow. A200c original Player/PerfectPair repeat refuses wallet175c even though its clipped150c result would fit; wallet200c succeeds and ends50c available/150c preview. After a paid filtered round, `r` can recreate the warned360c preview without changing receipt rows/meta, and `u` reverses that exact reservation.

**Availability and warnings.** A missing supplied spot limit or Commission-mode SuperSix is rejected by quote and removed from submission projection. No coefficient key alone enables SuperSix. Below-minimum accepted totals are labeled `preview`; coefficient/max-clipped confirmation exposes requested versus reserved cents. The UI derives preview minimum from supplied policy, not the old hardcoded constants. Basic bets remain independent of public card state and locked by App busy handling; new projection contains amounts only and reveals no pending cards.

## Deliberate differences and finite limits

These remain adaptations or unsupported branches, not newly closed ordinary evidence:

- **Zero-effective fractional residual:** native treats remaining room below one cent as a no-op rejection without history/FX. Actual JS's `n || originalRequest` fallback can continue validators with the original request after a zero replacement and can create a zero placement/history. Native behavior is deliberately safer, not exact reference parity for this unobserved edge.
- **Equal-priority insertion order:** source uses stable insertion order within main/side priority; native uses enum order. Main-first dependency is reproduced. Cases where side order changes partial acceptance remain unverified.
- **Undo/clear and cross-table sessions:** native retains undoable clear and preserved pending books across local tables. `App::undo_books` is global, so repeat's history gate can reflect edits from another preserved table. Reference resets/undoes the current preview on switching. Retain this as a documented local adaptation; do not infer a paid multi-shoe DEAL.
- **Full validator roster:** optional low-risk betting restrictions and configured whole-table min/max are not represented in this supplied policy. The observed per-shoe null table limits and unchanged reference defaults do not authorize inventing them. Enabled targets/custom configuration updates remain bounded by the known current policy.
- **Unsupported policy input:** `BettingPolicy` is a public mutable struct without a full input validator. The reviewed runtime paths use valid positive limits and positive rational coefficients; zero/negative denominators, reversed/zero limits, coefficients on main targets, extreme i64 books and arbitrary decimal-coefficient parsing are outside this review's safe supported envelope. Quote rejects several such states; projection may drop/trim them instead of producing the same fatal result. Before adding external policy import/live updates, validate the entire supplied map and bind enablement/round snapshots explicitly.
- **Dynamic configuration:** removal of the312-card heuristic is correct. Fresh defaults and explicit aged test policy are supplied snapshots, not a recovered server threshold or automatically changing shoe state. Actual `nextBetLimits`/`nextCoefficientReductions` application after public settlement remains open.
- **Ordinary acquisition:** no submitted target-specific mixed/capped book, fresh result, gross/net/balance and restored controls were captured by the recent bounded run. New native tests and forthcoming synthetic packaged journeys must not be labeled ordinary receipts.

The planned synthetic packaged case is a useful composed accounting check: Player50c+Banker100c → requested100c PerfectPair clips to75c, preview225c/wallet99775c. Submission removes Player50c first, lowering mains to100c; it then trims PerfectPair75→50c, so submitted Banker100+PerfectPair50 totals150c, refund75c and pre-result wallet99850c. That verifies ordered projection and wallet identity without claiming a browser witness. Its final settlement must use an independently asserted typed hand/receipt, not guessed seed payouts.

## Exact reviewed source bindings

Hashes bind the fixed source inspected here; later source/scenario/candidate changes require a refreshed binding. Character offsets and vendor formula authority remain in the implementation plan.

| File | SHA256 |
| --- | --- |
|`src/baccarat/rules.rs`|`fbce2e0ee3038858eb8db6f503c002fffb09628795713135789e2c497692df59`|
|`src/baccarat/app.rs`|`e900a2ec399ab9930d9828722c7205563089d7efa0c57de725b135b7f27507f7`|
|`src/baccarat/ui.rs`|`56b726be6c106be311392f973cd102f8f95167cd48a1308ef5e8116461c09b23`|
|`src/baccarat/capture.rs` unchanged|`ee475b466b62c76f2b452324d8165650a4009c343a89387d30284448efc73c10`|
|`tests/baccarat.rs`|`ca3d07c339971b5ef2eaa321b0b610a8e2aeef33fef764c8d764c88c1d7711b8`|
|actual game bundle|`61bd704692d9676293532420b9bef9dfd7f826cbade8317ff7614475f8fc9f59`|
|actual shared dependency|`6de9ab8cb7082d88b3ad950aa2de7151d364a9b7e7c68f56b7e359195bc42f3a`|

Completion states: capture partial; specification source-derived with documented adaptations; native source reviewed and focused tests reported by root, exact packaged candidate pending; PaperRNG/economics/onchain integration deferred.
