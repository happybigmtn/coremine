# Baccarat capped preview and submission presentation plan

Independent read-only design/evidence review,2026-10-13. No source, Cargo, browser, ledger or Git operations. This is a concrete implementation/test plan, not terminal admission or ordinary settlement proof. Read `REA.md`, the [cap/coordinator review](baccarat-cap-coordinator-review.md), the [bounded cap-settlement failure](baccarat-cap-settlement-followup.md), native Baccarat/menu/chip code and existing tests. Rules and funds remain standard-Baccarat-owned; siblings do not inherit this policy.

## Evidence boundary and decision

Implement separate game-owned **preview quotes** and **submitted books**, retaining the shared `b`/mnemonic/Enter and `i`/preset/Enter grammar. A positive effective increment remains selectable even when the requested chip exceeds coefficient room. Show the requested and actually reserved amount before confirmation and after acceptance. At Deal, remove/refund invalid preview targets before any fresh hand is consumed and settle only the submitted principal. Do not settle a visible below-minimum preview as though it was a valid submitted wager.

Ordinary aged A preview evidence shows Player/Banker/Tie100c each, requested Pair100c, effective60c, balance99640c and total360c. That camera/intent record does not supply a submitted Pair identity or settlement. Exact captured setup is72cards left/0.2 side coefficient. The later149-card/0.5 follow-up obtained zero wager debits and zero fresh rounds; it is not cap-to-settlement evidence. Historical hand counts or a native312-card heuristic cannot select the actual configured coefficient.

Actual loaded CDN SHA256 `61bd704692d9676293532420b9bef9dfd7f826cbade8317ff7614475f8fc9f59` supports coefficient/max clipping and a distinct minimum-filter transition. The exact source character offsets below were independently read. They are static observations, not execution coverage. Existing ordinary Player-loss replay remains ordinary; any added cap/filter control fixtures must say source-derived/synthetic until actual `PlayGame` target/stake, fresh result, wallet and controls are captured.

Tutorial discovery remains independent and open: `baccarat.discovery.tutorial-enter-exit.normal-demo` currently has no evidence. Reading help, inspecting source or running deterministic native fixtures is not entering the exposed tutorial and must not close that row.

## Concrete source/native differences

| Interaction | Exact retained source semantics | Current native gap and bounded recommendation |
| --- | --- | --- |
| Placement | `placeChip`407635 validates then reserves the whole updated preview; coefficient validator52101 clips increment to positive remaining room; no main or full cap is fatal. Min-spot54178 is a warning. | `eligibility` rejects requested chips/minimum early; menu disables them; success prints the requested amount. Quote once for display, recompute on Enter, reserve effective cents and snapshot only when the book changes. Do not silently clamp insufficient wallet from this evidence. |
| Submit | `currentValidBets`413441 revalidates increment0 against a copied preview; min warning without replacement removes target. `processBetsToSend`411327 installs valid book and reserves only its total. | `start_deal` consumes cards without filtering. Retain a typed submission report containing before-preview, accepted book, removed/reduced targets and exact refund. Keep failed validation from changing cards/history/receipt. |
| Last-book memory | `CH`210168 stores last bets per shoe **before** filtering. | Native `last_stakes` is produced from settlement's book. Preserve last preview separately if reproducing this source behavior; never confuse it with paid principal or change settlement authority to include removed preview. Actual repeat after this exception remains open. |
| Repeat | `isRepeatEnabled`408377 requires open betting, empty edit history, enough balance and no animation. `getRepeatableBets`413741 validates target amounts; `repeat`414700 sets/replaces the resulting whole preview and initializes history with `{}`. | Native `add_book(last_stakes)` adds to an existing book. For source-style Repeat, require the source-supported clean editing state, install one revalidated whole preview and make Undo restore the pre-repeat empty book. Do not call additive repeat faithful. |
| Double | `double`414972 copies whole preview, visits targets main-first, validates each increment and keeps a target unchanged if validation rejects it. Accepted increments can clip. Module31696 at419940 assigns main priority2/side1. One prior-book snapshot is used for the action. | Native double is atomic all-or-nothing. Implement a candidate whole-book result with per-target requested/effective deltas; publish one operation and one undo snapshot. Partial source-derived double must report partial changes rather than “Stakes doubled.” Exact ordinary cap/low-balance double remains open. |
| Undo/clear | Undo restores prior whole preview and reservation; clear sets empty book/reservation. | Existing App snapshot includes all local tables and one copied shared wallet. Preserve the actual whole pending book and one wallet once. Do not sum12 copied balances; changing cross-table persistence is separately unresolved. |
| Held keys | Keyboard mapping is terminal design. | Current guard blocks only Repeat Enter; held `r/d/u/x/Backspace` may mutate books repeatedly. Reject all non-navigation Repeat and Release before dispatch, retaining arrows/Tab repetition like other clients. |

Reference wagered Deal is one selected shoe. Free-hand/refund, six-shoe free batches and table switches are separate source/capture obligations, not authorization for a paid twelve-shoe coordinator. Keep commission/no-commission target availability and each shoe's supplied limits/coefficient map independent. Table selection may change the quote; Enter must revalidate against the selected current table/book/wallet rather than accept stale menu data.

## Keyboard and layout mapping

`b` opens the usual shared menu. Rows preserve unique bet mnemonics and requested chip identity. A clamped positive quote is enabled, with compact labels such as `Player Pair · +$0.60 of $1.00 · preview`. Already-full/no-main/unavailable/insufficient-funds rows stay disabled with explicit reasons. An invalid-to-submit but positive preview is selectable and identified as preview; minimum warning is not converted into a generic unavailable row. Mnemonic typing and chip focus never reserve funds. Enter revalidates, places the effective increment once and closes the menu. `i` retains the selected requested preset after clipping; the chip is not silently changed to a nonexistent60c preset.

Suggested readable accepted feedback at64×22:

```text
Player Pair: asked $1.00 → reserved $0.60
$0.60 below $1.00 minimum; removed at Deal
```

These are terminal words, not copied Evolution strings. Persist the target's actual reserved amount on the board/book, for example `Player Pair $0.60 preview`; avoid the current unqualified “placed.” Distinguish **Pending** preview from **Submitted/Active** principal while resolving. The available balance should reflect the actual reservation, not the requested chip. A zero-room rejection must leave balance/book/undo history/effects unchanged; show the reason, not success feedback or a chip pulse.

At64×22 the current four-row header has only two inner text rows: keep live balance/pending on one and Last-R returned/net on the other. Do not add a clipped third header line. The three-row chip/status area can hold chip presets, one persistent submission line, and one journey/warning line. During a hand, reserve an actual line for:

```text
Submitted $3.00 · refunded $0.60
```

The next journey line carries public reveal/locked-controls state. This is necessary because current busy rendering replaces `app.message`: putting the refund only in `start_deal` message would make it immediately invisible. On wide layouts, add removed/reduced target names to the same submission summary or the active-book panel. At compact width keep exact money visible; detailed target information can remain in its board row and help text. Keep previous completed receipt explicitly labeled Last Rn through new previews/validation failures; source-inferred refunds are editing consequences, never winnings or a second completed receipt.

Space accepts the valid filtered book and starts one fresh hand. Before any card appears, the below-minimum target is removed and exact refund is visible; submitted principal is now the amount eligible for payoff. If every target filters out, the terminal must return a clear no-valid-wagers state without consuming cards/rounds. This empty-submission no-play rule is a deliberate native safeguard unless its exact browser control gating is separately established. Explicit `f` free-hand behavior remains a separate journey. No result, full hand total, future winnings or payout effect may be shown before its public reveal gate.

If source-style Repeat/Double differs from existing local policy, update help and acceptance tests together. Whole-book partial double feedback should name requested versus effective increase, such as `Double: requested +$3.60, reserved +$3.20`; no blanket success label when a target did not double. Undo refunds exactly the effective book delta in one action. Selected bet/chip/table focus should remain stable through quote acceptance and rejected actions; no new popup grammar is needed.

## Literal test oracles and meaningful verification

Use actual game-supplied configuration maps or explicit source-derived injected test configurations, never an accidental aged-shoe heuristic. Existing `App::new`, `table_mut`, `handle_key`, TestBackend drawing, `tick`, `resized` and `result_rows` are sufficient seams. Add narrow game-owned quote/submission APIs; do not introduce a universal settlement or wager framework. The following are unexecuted proposals in this review:

1. **Ordinary-shaped preview, source-derived submission:** start100000c with mainsPlayer/Banker/Tie100c each and coefficient0.2. `b→pp` highlights without debit; requested100c yields enabled60c quote. Enter gives99640c/Pending360c, correct target60c and requested/effective text at64×22/132×40. A second Enter at full cap must not debit, snapshot or pulse. Undo returns99700c/Pending300c, then redo the single placement for submission testing.
2. **Minimum filter/refund:** with Pair nominal min100c, Deal removes60c and refunds to99700c/Active300c before cards. Summary remains visible while revealing. The removed target contributes no settlement row, principal, gross/net or payout cue. A synthetic Player8/Banker9 commission outcome for the three mains has gross195c/net−105c/final99895c; this literal oracle is source/help-derived, not an ordinary mixed receipt. Normal/reduced/skip must agree and credit once.
3. **Minimum-compliant clip:** same300c mains/coefficient0.2 with PerfectPair min50c produces60c valid submitted stake. It is a separate source-derived fixture, not the Pair ordinary target or a captured PerfectPair settlement. Change current limits between menu opening and Enter and require refreshed accepted amount or explicit refusal with no stale debit.
4. **Existing amount and max room:** sideexisting20c, cap60c, requested100c gives40c increment/new60c. Independently test configured target-max room rather than coefficient room. With zero room/no main/unavailable Super6 or insufficient wallet, both direct Enter and menu selection must preserve all money/book/history. Fractional-cent coefficient rounding beyond exact20%×300c remains unresolved until the precise source rounding and configuration rule are pinned; don't let tests invent it.
5. **Whole-book double/undo:** Pending mains300c+side60c under0.2 becomes mains600c+side120c, total720c and balance99280c; the added reserve is360c. One Undo restores the complete360c book/balance99640c. Add a separate target-max-clipped double: e.g. configured Player max150c, Banker max200c, existing100c each allows Player+50c/Banker+100c; expected preview350c rather than a falsely labeled400c. Test every target increment/order, no-op/partial outcomes and exact one-operation undo. Affordability/global-limit gating follows pinned source config, not ad-hoc per-target wallet clipping.
6. **Repeat authority:** preserve a per-shoe previous preview containing the filtered60c target separately from submitted300c. A clean rebet validates/replaces the whole pending preview once and never adds duplicate principal. One Undo restores empty current book while retaining previous completed receipt. Current editing/nonempty-history/no previous book/insufficient funds rejects Repeat without mutation. Different-shoe Last preview identity must never be reused by name similarity.
7. **Keyboard repeat/release and stale focus:** hold `Enter/r/d/u/x/Backspace/Space/f` and verify no extra funds, history, round or animation changes; arrows/Tab remain navigable. Chip highlight and bet mnemonic prefixes stay read-only; accepted quote renders consistent effective amount. Menus/receipt modal/help close keys should preserve the existing host selector/session behavior.
8. **Public-money gates:** establish an immutable prior completed receipt, apply preview/filter/refund, then replace hidden future cards/outcome while holding identical public prefix and compare full64/132 buffers. Live reservation/refund changes are allowed; future winner/score/gross/net/results are not. Only current submitted book settles, and repeated skip/tick cannot pay twice. Resize preserves the accepted submission summary and amount while canceling cosmetic effects; rejected input never rearms effects.

Run these through normal/reduced rendered buffers and named Cargo tests once implemented. Then independently drive fresh colored packaged keyboard processes bound to exact candidate/fixture/config hashes, including cap rejection, one-step undo, clipped double, minimum refund, public reveal, settlement and restoration. These native scenarios establish implemented behavior only; leave ordinary cap-to-submission, repeat/double, tutorial, mixed wins and next-config transitions open until their actual browser witnesses exist.

## Reviewed bindings and completion states

| Artifact | SHA256 |
| --- | --- |
|Cap/coordinator review|`d76e7127e8895b1fa9b96b2c524cc3ccfe5ed25518d634a363945707c8ae4df6`|
|Bounded follow-up failure|`f42e412492451778fbc2babdb706053ea72f056f0e45df4078fb3b893b9fd9f2`|
|Baccarat captured configuration|`7d86bf472b138e3043cdc67429bc636559243fc7ba4a6f06fbcaa787dedd095d`|
|Native App|`9404b5351f994b0d22ee7fd7cdf79af447f41e079c1cabe257a9306995f71572`|
|Native rules|`711f6a24e9895d52fc102a5d6b3db51be23437d589ff83399bbe8c2ef751e45e`|
|Native UI|`08051b28dfd833685a502cf1ae754b9120ada83b3141ba6ada421de1d9712257`|
|Existing Baccarat tests|`cc15afbc52326f9c8d1e7fb9bb5c5548e989d20a9bca1524d4227357b6235215`|
|Shared keyboard navigation|`e0958af43103a5c8c4aae875e7d53024dd2ce7324e2e1be606f3ad5a10ef6ec0`|

Capture: ordinary capped preview partial, cap-submission-settlement absent, tutorial open. Specification: source-supported transition/control mapping proposed with explicit native adaptations. Terminal: no new implementation or tests executed by this review. Engine integration: deferred; no PaperRNG, economics or onchain changes. Actual commissioned/no-commission configs, repeat/double clipping/eligibility/rounding, table switch refunds and related sibling behavior remain independently tracked.
