# Lightning Blackjack partial-principal presentation review

Independent read-only source, focused-test and packaged-frame review completed. All four final colored normal/reduced64×22/132×40 journeys pass the scoped accounting, public-card and adjacent-chip presentation checks, including actual visible effect progression. The final binary is `9a3ad7c4d4f1e859f717cf90f60aa952286504bdf70652ce91992a9e20461597`. Both identified failures and their corrected candidates remain separately recorded below. This reviewer ran no browser, Cargo or Git command and edited no source or existing coverage ledger. The scope is the ordinary earning2×/$1eligibility→two-$1above-limit purchase→Stand/loss journey; mixed winning/natural/push/split/double rules remain open. Root owns broader full-suite/PTY admission and the final Git candidate.

## Historical d585 candidate and focused proof

Binary SHA256: `d585219d05d98718ef3e3afd30b04f73a870105b77841985e4d666c233286507`. Source/test hashes below independently match `research/evidence/terminal/lightning-partial-journey-v1/candidate-before.json`. The retained Cargo log contains155 named passing tests, including10 Lightning Blackjack tests. Retained candidate metadata records successful Clippy-Dwarnings and build commands; this reviewer did not rerun them.

| Reviewed file | SHA256 |
|---|---|
|`src/lightning_blackjack/app.rs`|`1be00982edc2f98a6d31cfe09966c0a2af7d4fd10f16dc9a132bdc0e63ab227a`|
|`src/lightning_blackjack/ui.rs`|`08a5339aaa1fa41797443f6d7248cd28c5f268dd88461483eba518f53fc7fb0c`|
|`src/lightning_blackjack/rules.rs`|`15ebc05a5b058c8f1a812ba1549105ab9b000475b050d8e91eb6766448c2ec96`|
|`src/lightning_blackjack/capture.rs`|`8fa291cae4d57186c43d11d420771047cd430811f083e57b796fee7fb5dcd47f`|
|`tests/lightning_blackjack.rs`|`0e40692e44a066b934ff9ea5a4f46fea1dca1fad7e05d0c1f1f4d35e5acde4cb`|
|`games/lightning-blackjack/fixtures/ordinary-earned-two-mixed-loss-journey-001.json`|`e467fbae9bb31d771a4a0b988f95a0f3a08e0d571e53076773f6d2b98cd4c96f`|

The joined fixture retains the two ordinarily observed standalone card/money projections and validates matching balance, earned multiplier and eligible principal at their boundary. It does not fabricate a positive mixed payout. Replay now consumes its preceding earning hand before the mixed loss; third deal is refused instead of falling back to local RNG.

`ordinary_two_round_keyboard_journey_earns_carry_then_separates_each_chip_and_loss` covers both sizes and both motion settings. It checks no highlight debit, actual first public player cards/hidden dealer, earning carry2×/$1limit, first qualified chip, second ordinary chip, exact fee/total/debits, held Enter refusal, actual EffectManager running/expiry or reduced absence, adjacent allocation rectangles, resize cancellation, mixed loss/frozen LAST amounts/current carry clear, once balance/fee, rebet/undo and exhausted replay refusal. Its whole-screen text and adjacency assertions do not alone prove which region changes color. Final serialized process-state color checks are required for that narrower visual property.

## Source presentation and effect routing

The two labeled portions occupy adjacent full-width half-regions in the three-row strip below the card stage. At64×22 the regions are(x0,y17,w32,h1)/(x32,y17,w32,h1); at132×40 they are(x0,y35,w66,h1)/(x66,y35,w66,h1), derived from actual frame/layout. Exact fee/total and limit text occupy the following row. Compact card stages use public labels when card tiles would not fit; they do not substitute private ranks/totals. Color-independent `Qualified`/`Ordinary`/`LAST` labels preserve identity in reduced motion and all themes.

Betting uses current stakes/qualification/fee. Committed hands use frozen `round_stake`, `round_lightning`, `round_fee`, `round_multiplier`. Settled chips are explicitly LAST: consumed2× remains on LAST qualified principal while the carry panel shows current1×/$0eligible after the loss. The `Next ≤17…BJ` row lists score-dependent future offers, not actual earned carry. It must not be read as a literal `NEXT1x` label. Fresh rebet suppresses LAST chips and is entirely ordinary after carry clears.

`place` creates effects only after successful model placement/debit. For each positive added portion, the effect targets only its current allocation rectangle, keyed by(`allocation`,portion index). Qualified arrival fades WHITE→semantic GOLD; ordinary arrival fades GOLD→WHITE, each220ms/SineOut. A rejected placement and a focus change add no effect. The duration is an original terminal adaptation, not an inferred browser duration. Rendering clears allocation geometry before minimum-size fallback; resize cancels active effects. Existing card effects use independent geometry and the same manager, so accounting/public card gates remain game-owned.

## Retained first-pass failure

The first native normal-motion scenarios sent second-book `b`7600ms, `m`7800ms and Enter8000ms before the earning hand restored input. Actual132-normal frames around8350ms still showed$1000 with zero exposure. Enter8500ms consequently bought only the first qualified$1, leaving$998/$2exposure. Deal9000ms refused `Replay requires original stake and fee`; no mixed second hand occurred. The64-normal record failed the same semantic boundary. Both process exits were0 with owned cleanup, which does not make either a successful journey.

Root acknowledged and preserved all four initial records/scenarios/manifests under `before-normal-readiness-fix/`. Historical failed-normal SHA256s are `4b17d7bb9d374e00dd6cee43b468f7812f378cacfd06bb6d03826955ebf6b1ec`(132) and `b1168e58df9a92ca0b0204f23d6849b1a542b19787a78c6c9abf105bf7c85c58`(64). The two initial reduced-motion records completed the mixed loss; they are retained as first-pass evidence, not final admission.

Root changed scenario input scheduling only: second-book b9300ms/m9500ms/Enter9700ms+10200ms/deal10700ms/Stand13100ms/rebet18800ms/undo19300ms/third-deal19800ms/quit20300ms, with the same binary/source and explicit `NO_COLOR:""`. No game-clock instrumentation or reduced-motion baseline substitution was used. This larger readiness margin is still a fixed schedule; final admission must inspect semantic restore/purchase/deal/settle states rather than infer them from elapsed time. A reusable state-based native scenario driver remains outside this narrow patch.

## Corrected final process admission

The corrected132-normal record reaches the full earning→two-chip→mixed loss→rebet/undo journey; read-only inspection found a separate visible-color failure before final admission. At the actual qualified `●` cell(x10,y35), foreground remains `#ebe6d6` at9710,9740,9780,9810,9850,9880,9920,9950,9990ms. The added qualified effect runs internally but has no visible color progression. The ordinary `●` at(x75,y35) changes `#dabc7a`→`#ddc999`→`#e0d3af`→`#e4dbc1`→`#e8e1cc`→`#eae5d3`→`#ebe6d6` across10210–10420ms, while qualified stays white. Root was notified immediately.

The allocation renderer called `text(..., GOLD)` and then `.style(Style::default().bg(FELT))`. Shared `text` stores foreground in Paragraph style; the second style setter replaced it with an unset foreground. Thus qualified base inherited WHITE and its WHITE→base fade was invisible. EffectManager running state alone could not certify visual arrival. This was a presentation defect, not an accounting or private-card leak. Root acknowledged it and preserved the52record text/accounting candidate under `before-qualified-color-fix/`; d585 is not admitted for the requested qualified-arrival cue.

All four corrected d585 journeys independently pass money/public-card checks, with2,468rendered frames:716(132normal),549(132reduced),603(64normal),600(64reduced). Both normal second-hand prefixes10800–13000ms contain no hidden2♥/3♣/6♥ or loss net; first loss money appears with all four dealer faces public. The complete capture restores carry/fee/balance correctly and refuses a third replay. This historical financial proof remains separate from the failed qualified color cue.

Root now sets foreground and background together and adds actual cell-color assertions for first qualified WHITE→GOLD(normal)/stableGOLD(reduced), second ordinary GOLD→WHITE(normal)/stableWHITE(reduced), and qualified remainingGOLD during the ordinary addition. The final new binary and fresh four records are independently admitted below; no earlier record is silently promoted to that new visual candidate.

## Final corrected visual candidate

Current binary bytes independently hash to `9a3ad7c4d4f1e859f717cf90f60aa952286504bdf70652ce91992a9e20461597`. The final `candidate-before.json` and every final process manifest bind that identity. The unchanged app/rules/capture/fixture hashes remain those in the historical table. Final changed source/test hashes are:

| File | Final SHA256 |
|---|---|
|`src/lightning_blackjack/ui.rs`|`441ff371cc3ef28d93b83ad87fb3ec9f29fd8efee49e926c8ead99af1142aa4d`|
|`tests/lightning_blackjack.rs`|`66d0ca35962617f5fe41085418d31561bdf16c66f7444c57fab3af63f893563c`|

These five source/test files and fixture were independently checked against the final guard. The retained final Cargo log has155 named passing tests, including10Lightning Blackjack tests; root's successful Clippy/build records are bound to this new candidate. The focused test now also inspects actual chip-cell foreground colors before/after each cue, rather than treating manager activity as visible animation proof.

The four final manifests explicitly set `NO_COLOR:""`, bind quit20300ms/purchase9700ms, exit0/nottruncated, and verify owned process-group cleanup with temporary-root removal. Some manifests record inaccessible unrelated `/proc` entries; owned cleanup does not certify every unrelated host process. No browser/game-clock timing instrumentation was added.

Evidence base: `research/evidence/terminal/lightning-partial-journey-v1/`. All frame coordinates and sequences below are read from actual retained rendered/serialized frames, not manually reconstructed monetary text.

| Final record | SHA256 | Frames | Earned carry seq/ms | LAST mixed loss seq/ms | Stable ready seq/ms |
|---|---|---:|---|---|---|
|`native-lbj-partial-journey-132-normal.json`|`492b88bab1e25994650ca110f46fb85c665a50178214ee7f6ea70587b92313eb`|656|245/7880|529/16570|586/17890|
|`native-lbj-partial-journey-132-reduced.json`|`88783a3d923033224a17b6f27995b714f809d004ad4acc14c186f02a397c3af3`|572|99/3310|372/13110|500/17880|
|`native-lbj-partial-journey-64-normal.json`|`3a1606ee913563a9a1b576c0f2ab50092b1b1e80b4b8416aef6d5385a6bc1f72`|608|238/7860|493/16500|534/17910|
|`native-lbj-partial-journey-64-reduced.json`|`873332ce94e4131cf947ad3c052abeab1367ad91115e5077211177dbed2d5cd3`|608|104/3300|394/13100|534/17900|

All2,444frames belong to the final candidate. At9200ms the earning result has balance$1000 and zero exposure with public carry2×/$1eligibility; highlighting the second-book Main target does not debit. At10000ms the first purchase has balance$998/exposure$2, Qualified$1@2×/Ordinary0/Fee1. At10600ms the second purchase has balance$996/exposure$4, Qualified$1@2×/Ordinary$1/Fee2, with `Lightning limit reached`. Header active4 already includes fee2; the two additive principal regions sum2, not4. No fee double-count was observed.

Normal second-hand prefixes10800–13000ms contain no hidden2♥/3♣/6♥ or loss net. The first loss-money frame contains all four public dealer facesK♣/2♥/3♣/6♥. At the stable ready anchors the header shows$996/active0/returned0/net-$4; allocation shows LAST Qualified$1@2× plus LAST Ordinary$1 and Last fee2/total4, while current Carry is1×/eligibility0. Dealer public21/player public10 and BETTING RESTORED are readable at both sizes. Reduced motion reaches the same values immediately after Stand without normal pacing. Rebet around19100ms shows entirely ordinary$2/Fee2/exposure4/balance$992 with no LAST chips; Undo around19600ms restores$996/zero exposure. Third deal around20000ms is explicitly refused as capture-complete, with no RNG fallback or extra round.

Serialized ANSI was independently decoded using the installed xterm headless terminal. Visible `●` anchors are qualified(x10,y17)/(x10,y35) and ordinary(x41,y17)/(x75,y35) at64/132respectively. In132normal the first qualified cue progresses pale`#e3d8ba`→`#decca0`→`#dbc38c`→`#dabd7d`→`#dab974`→GOLD`#dab871` over9720–9910ms; Ordinary○ remains MUTED`#7d978f`. The second ordinary cue progresses`#daba75`→`#ddc896`→`#e1d3b0`→`#e5dcc2`→`#e8e2ce`→`#eae5d4`→WHITE`#ebe6d6` over10220–10450ms; Qualified● remains exactly GOLD throughout. Compact normal likewise has seven sampled foreground values on each added portion and unchanged qualified GOLD during the second cue. These samples confirm target-localized visible progression under the nominal220ms effect, allowing frame/input sampling boundaries rather than claiming an exact220ms wall-clock screenshot interval.

Both reduced records have one stable GOLD color for qualified and one stable WHITE color for ordinary, with no placement gradient. Unused/zero chip glyphs are MUTED before addition and after Undo. Normal and reduced modes retain legible labeled final positions after effects expire. This proves the corrected placement cue and portion identity; it does not prove every card/result effect pixel or browser choreography/duration parity.

## Finite gaps

Compact last-fee explanatory suffix and right-sidebar settlement rows clip; exact LAST fee/total and the header's aggregate net remain readable in the final normal/reduced frames. The final compact concise three-line footer shows all essential bet/chip/deal/decision/undo/clear/repeat/help/host keys; previous verbose hint clipping is not carried forward as a final failure. Current returned/net header and old sidebar rows remain visible while constructing a new book without a LAST caption; newly purchased allocation chips are distinct, but historical summary labeling is incomplete. The consumed LAST row lacks an explicit round number. These are presentation limitations, not fabricated current balances.

Per-effect pixel/browser interpolation parity, public-score offer highlight and the browser's award-beam equivalent are not fully implemented by this placement strip. Rejected insufficient-balance/over-limit ordinary purchases and undersize live recovery need separate focused visual witnesses; source inspection alone does not execute them. Resize effect cancellation is tested with state assertions, but the four final process cases do not perform a live resize. Captured earning and loss are a narrow authority boundary; no positive mixed, natural, push, fractional, split/double/insurance or cancel/reload policy is closed. These four records are native replays of the retained two ordinary browser hands, not four new browser sessions. Capture/specification remain partial overall; scoped terminal journey/visual admission passes. Engine/economics/onchain integration remains deferred.
