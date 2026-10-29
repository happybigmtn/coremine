# Baccarat submission presentation review

Independent preflight review,2026-10-13. Read-only source, retained actual native process frames/timestamps and ANSI cell reconstruction; no browser, Cargo, source or Git operations. Only this report was written. This review covers source-informed local Baccarat cap/filter controls, not a newly captured ordinary Evolution settlement.

## Preflight state and material finding

The four preflight records bind binary SHA256 `7c1bc0530c77b0478b945544c96ea6a2287526d29f8add947f85dc9aeee3d15e`. Exact money, filtered submitted principal, persistent refund feedback, once settlement, original-preview Repeat and free-hand repeat preservation pass in inspected actual frames. Final guarded candidate approval is pending; source/files may still change.

**Compact pre-confirmation clamp feedback is clipped.** At64×22 the selected Perfect Pair menu row ends `Perfect Pair · $0.00 reserved · 25:1 /200:1 · reserv`, hiding the effective$0.75 before Enter. Post-acceptance requested/effective text is readable, but it cannot replace pre-confirmation visibility. Put requested/effective increment before payout ratio/current-book suffix, or provide a concise quote-first row. Add a rendered-buffer assertion for selected quote content before Enter at64×22 and132×40, with balance unchanged until acceptance.

Existing compact controls are also clipped: the first footer line ends at `u`, and the host footer overwrites the second at `f free ha…F1 games`. Repeat/Double/clear/help are inaccessible as visible hints there. Shorten/reorder local hints using the shared host-footer reservation. This is a presentation limitation distinct from correct accounting/controls actually executed by these scenarios. Chip preset7 is shown as `$500` without decimals at the right edge, an existing width limitation rather than a denomination change.

## Exact preflight artifacts

Artifacts are under `research/evidence/terminal/baccarat-submission-preflight-v2`. All REA6.2 manifests select `--game baccarat --seed42 --theme casino`, explicit `NO_COLOR:''`, and intended size/normal or reduced flag. These are generated local/source-informed fixtures, not ordinary capture replay. All exit0 without truncation, report verified owned-process-group cleanup and removed temporary root. Together there are1182 rendered frames.

| Record | Frames | SHA256 |
| --- | ---: | --- |
|`native-baccarat-submission-64-normal.json`|365|`5e4a3c0c77b8b9a6e6378464d3d8de751c4554d64b08e77cc9abe29794b82ed6`|
|`native-baccarat-submission-64-reduced.json`|160|`163c76d54ff7c81a0a5842d982ec001b9e817756bcc3b3429be55489b9fcc13d`|
|`native-baccarat-submission-132-normal.json`|486|`dec026ebc650bb2322800e3e35ebf6cbc03aeff583fe5bc3131fb0e5e4ce61f6`|
|`native-baccarat-submission-132-reduced.json`|171|`3c132807b89f9a89276fb14662cde43b1921d12d0bee66dc8c5e2eda45806f9a`|

## Actual interaction and money progression

Inputs place Player50c, Banker100c, then requested PerfectPair100c. Combined main150c at0.5 permits75c reserved PerfectPair, yielding pending225c and wallet99775c. Compact normal frame52/1110ms and wide102/1110ms visibly say `Requested $1.00 · reserved $0.75 · Perfect Pair`. Board shows the actual75c stake; initial Player50c is explicitly preview-only/minimum$1 at Deal. No nominal100c over-debit occurs.

At Deal1600ms the Player50c is removed. Main100c now allows PerfectPair50c, trimming another25c. Total refund75c leaves submitted150c and wallet99850c. This is the source-informed **single validation pass**, not an invented second minimum sweep. Actual compact normal68/1600ms and wide140/1600ms show `Deal $2.25 → $1.50 · refund $0.75`; complete frames79/1810ms and94/2210ms(compact) retain that line beneath locked/reveal status. It remains through later reveal and result; reduced captures preserve it after immediate cosmetic completion. It is not lost behind busy `app.message` substitution.

The generated first outcome is Player3/Banker3 Tie. Paid receipt consists of Banker100c returned100c/net0 and PerfectPair50c returned0/net−50c, aggregate stake150c/gross100c/net−50c/final wallet99950c. Compact modal171/4610ms(normal) and94/2300ms(reduced) shows only those two rows, TOTAL150c, before-credit99850c, after-R1 99950c and exact detail amounts. There is no Player50c payoff row, no25c rejected-piece row, and no refunded75c counted as winnings. Header separately shows Last R1 with Returned$1/Net−$0.50.

Repeat after result installs the original225c preview (including Player50c and PerfectPair75c), rather than the150c submitted book: wallet99725c/active225c, prior Last-R1 money unchanged. One Undo returns99950c/active0. Explicit free hand then produces Last R2 with no wagers/gross/net and unchanged99950c. A second Repeat restores the same225c preview after that free completion; Undo again returns99950c. Both normal/reduced sizes display these consequences. This is implemented source-informed native behavior; actual ordinary repeat-after-filter/free-hand has not been captured.

## Public cards, timing and cells

Normal captures reserve/filter/refund before any face is shown, keep gross/net unchanged until settlement and show actor-owned anonymous backs during the early deal. Actual first-public sequence:

|Face|64×22 normal sequence/time|132×40 normal sequence/time|
|---|---|---|
|Player3♦|102/2490ms|181/2510ms|
|Player10♥|107/2650ms|186/2680ms|
|BankerK♥|113/2860ms|191/2860ms|
|Banker10♠|118/3030ms|196/3030ms|
|PlayerQ♣|128/3370ms|207/3380ms|
|Banker3♥|138/3710ms|218/3740ms|

Settlement/restoration occurs compact160/4420ms and wide244/4430ms, after the full public result. While the last Banker card remains a back, only partial Banker total0 and public Player3 are displayed, with REVEAL/locked state and persistent refund line. No final Tie or last face occurs before its gate. Reduced mode publishes the same full hand/result at1600ms without requiring the normal cosmetic delays. A raw frame can contain a partial PTY repaint chunk; complete adjacent frames, not transient line/serialized mismatches, provide UI state authority.

Actual ANSI reconstruction at compact92/2150ms and wide171/2160ms shows anonymous Player backs in actorGREEN`#74d8a8` and Banker backs in actorRED`#dc695c`. Those colors encode already-public side identity, not a hidden rank/suit. At compact129/3400ms and wide209/3420ms the new public PlayerQ♣ is still in its bounded fade while earlier Player faces are stable GREEN and Banker faces stable RED; remaining Banker3♥ is anonymous. This verifies colored native reveal progression, not exact Evolution camera timing or a new capture obligation. Independent hidden-card value substitution remains the focused-test/privacy seam rather than something one generated outcome alone can prove.

## Focused source/test reading and pending final gate

Read the current quote/submission implementation and new Baccarat tests. Per-shoe `BettingPolicy` maps replace the old cards-dealt heuristic; quote separates requested/effective cents; submit stores the pre-filter preview, refunds only rejected pieces and marks the accepted book. Submission summary is scoped to the selected table. Held non-navigation Repeat/Release is rejected. Prior completion identity remains independent of new previews/free hands. One typed test injects its synthetic result explicitly and does not claim ordinary evidence.

Tests propose useful independent literal oracles:300c mains/60c aged Pair preview/refund; quote wallet/minimum gates; pure one-pass fractional trim; empty-invalid book retaining RNG/receipt/control state; partial main-first double/whole undo; full original-preview Repeat affordability; held shortcuts; and free-hand repeat preservation. Root reports21 focused passing tests. This reviewer read their assertions but did not execute Cargo or independently bind a retained full candidate log in this preflight.

Before final admission: fix or explicitly retain the compact pre-confirmation quote truncation; bind current source/tests/config and final binary; inspect fresh four colored records for clamp amounts, refund persistence, paid rows, public gates, repeat/free-hand and footer. Preserve these preflight artifacts and findings as predecessor evidence if the candidate changes. Ordinary cap-to-submission settlement and tutorial discovery remain open; PaperRNG/economics/onchain integration remains deferred.
