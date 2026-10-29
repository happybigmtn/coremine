# Baccarat submission v2 — bounded ordinary-capture limitation

**No ordinary wager or settlement was captured.** This attempt produced zero `PlayGame` submissions, zero `GameResult` receipts, zero confirmed stake debits, no fixture, and no coverage closure. It did acquire the actual game iframe, fresh configuration and independently hashed CDN bytes. The clipped Perfect Pair settlement requirement remains open.

Capture is **partial**; specification has **static corroboration only** for the cap policy; terminal validation was **not run** in this campaign; PaperRNG/economics integration remains **deferred**. Existing native tests cannot convert this failed source journey into ordinary parity.

## Bound and custody

One owned profile on port 9359 ran from **14:09:34.491 to 14:17:34.491 UTC, 2026-10-13**, with a limit of three paid rounds. The last recorded native gesture was the inactivity-resume press at 14:15:41.661. A queued table-focus request was discarded after the deadline and never executed. Final recorder bookkeeping ended 11 ms after the deadline; that was not another game action. The driver and browser exited and the owned port was verified closed. See [ownership](../../../research/evidence/catalog-comparison/baccarat-submission-v2/ownership.json), [recording](../../../research/evidence/catalog-comparison/baccarat-submission-v2/recording.json), [discarded queue](../../../research/evidence/catalog-comparison/baccarat-submission-v2/discarded-command.json) and [cleanup](../../../research/evidence/catalog-comparison/baccarat-submission-v2/cleanup.json).

A mistaken background-timer switch was removed by restarting the **blank, unnavigated** browser before baseline navigation. That preparation failure is retained in `bootstrap-correction.json`; baseline recording did not use it. No game timers, outcomes, RNG, balances or session results were patched.

## Fresh acquisition and its limits

The actual iframe was `/frontend/evo/r2/` on `showcase.evo-games.com`. Its main CDN response, source record **7**, was HTTP 200, **849,355 bytes**, vendor path `/frontend/evo/r2/js/rngbaccara.regular.52e67a61.js`, SHA-256 **b186f40e14e24c30312ebe43bbdf1acea58c9e93a6370a00952bb36afde95dd1**. The campaign retained 21 response records representing 18 unique source files; every saved source hash matches. This is a newly captured build, not an inherited `61bd…` identity. See [source/motion integrity](../../../research/evidence/catalog-comparison/baccarat-submission-v2/integrity-and-motion-summary.json).

Passive traffic retained **195 events with zero dropped events**. Fresh `GameSetup` messages occur at indices **12, 141 and 143**, version `14.20260907.160426-98c165e0`. Commission A remained at **42 historical games and 212 cards remaining**. Perfect Pair was configured at $0.50 minimum/$100 maximum with a **0.5 main-bet coefficient**; Player/Banker minimum was $1. Thus $1 main exposure permits a $0.50 Perfect Pair cap under the reviewed static policy. No placement, clipping or submitted-book acceptance was witnessed. The coefficient map's Super Six entry does not itself enable a Commission Super Six target. Public configuration is in the [structured report](baccarat-submission-v2.json); full private traffic is [retained](../../../research/evidence/catalog-comparison/baccarat-submission-v2/network.json).

Normal-motion screencast recording retained **1,895 independently hash-checked timestamped frames**, including 1,885 from the game popup and 10 from the marketing page. The popup's largest gap was **65.685 seconds** (five gaps over one second). This is not uninterrupted motion evidence and contains no qualifying deal/reveal/settlement sequence. Reduced motion was `no-preference`; passive network/runtime observation and ordinary pointer inputs were kept separate from outcome/timing instrumentation.

The installed REA **6.2.0** scenario/value/observation schema files were inspected and copied independently of newer 6.4 source documentation. Their provenance is retained in `installed-schema-sources.json`. No REA browser scenario was executed in this attempt; iframe/CDN capture used the companion browser. Schema inspection alone is not execution evidence.

## Why the ordinary journey stopped

The native join input used the current DOM rectangle plus the observed iframe offset and a 120 ms mouse press. Its readiness predicate searched case-sensitive `Perfect Pair`, while the actual DOM used `PERFECT PAIR`; the timeout was an oracle defect, not proof that joining failed. Later DOM observations did show the A-table title, limits and historical roads.

However, screenshots continued to show a hall/table-selection camera scene. Betting-grid/footer rectangles were zero-sized and no visible chip selector or qualified target geometry was established. The DOM-visible balance stayed **$1,000.00**, total bet **$0**, and A's history never advanced. A later inactivity pause cleared after the logged center press, without any wager. See `after-join-probe`, `current-camera-scene`, `camera-ready-recheck` and `resume-inactivity` PNG/JSON pairs in the private campaign directory. A popup/context or scene-transition mismatch remains a **hypothesis**, not a proven root cause.

The driver also counted paid rounds using the outer message type instead of nested `payload.type`. Independent normalized traffic establishes zero `PlayGame` here, but the driver counter cannot be trusted for future round limits until wrapper parsing is corrected. No DEAL was attempted in this campaign.

## Static comparison and remaining acceptance

Matched fresh/retained source functions preserve main-before-side checking, remaining-cap clipping, coefficient-before-maximum-before-minimum/funds ordering, per-selected-shoe limits, and `currentValidBets` cleanup before reserving and serializing `{spot, amount}`. Relevant fresh byte offsets are **52527** (coefficient validator), **411354** (validator order), **411801** (processing), **413915** (valid-book cleanup) and **471391** (PlayGame constant). Minified identifiers/module IDs differ; this is reviewed function semantics, not byte-identical modules or full-build equivalence. [Offsets](../../../research/evidence/catalog-comparison/baccarat-submission-v2/source-policy-offsets.json) and [old/new excerpts](../../../research/evidence/catalog-comparison/baccarat-submission-v2/source-policy-comparison.json) preserve that boundary.

The next decisive capture must bind the live Runtime context to the actual screenshot popup/canvas ancestry, qualify a visible settled table/chip selector, then verify one small base bet and submit immediately. Only an observed clipped side stake plus serialized fresh `PlayGame`, fresh result, debit, return/refund, visible final balance and restored controls can close this requirement. No tutorial, synthetic fixture, native-only test or historical road outcome was promoted to that evidence class.
