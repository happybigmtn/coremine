# Lightning Blackjack partial-principal presentation plan

Independent offline inspection of retained ordinary evidence, current Lightning Blackjack UI/input and shared presentation conventions. This is patch guidance, not an implemented or validated presentation claim. No browser, Cargo, source, existing-ledger or Git action was performed. Root remains the source integrator. Full mixed winning/natural/push/split/double payout policy is unresolved and must not be implied by this layout.

## Ordinary facts inspected

The sanitized authority is `lightning-partial-followup.json`, witness `LBJ-PARTIAL-LOSS-001`. Its ordinary earning hand returned$2 on$1 principal+$1fee, awarded2×, and established$1 eligible principal for the following hand. The following ordinary book had two separate$1 additions:

| State | Qualified principal | Ordinary principal | Principal total | Fee | Total exposure | Balance |
|---|---:|---:|---:|---:|---:|---:|
|Before book|$0|$0|$0|$0|$0|$1,000|
|First accepted chip|$1|$0|$1|$1|$2|$998|
|Second accepted chip|$1|$1|$2|$2|$4|$996|
|Settled loss|Historical$1|Historical$1|Historical$2|Historical$2|Live$0|$996|

The actual accepted Game has three typed bets: Main1, LightningMain1, LightningFee2. All three return0 after player2C/8D10 stands against dealerKC/2H/3C/6H21. Carry and eligibility clear; TOTAL BET0 and enabled REBET are visibly restored. No next rebet was executed. Native historical matching captures prove arithmetic/keyboard behavior, not the new spatial/impact mapping.

I independently inspected both actual placement screenshots. First chip is in the central Lightning ring labeled2×. After the second addition, the same qualified$1 chip is on the left in its ring and a separate ordinary$1 chip appears to its right; the tooltip reads `Lightning limit reached`. A normal decision-stage frame retains both chips under the player cards. The independently retained first-hand award frame shows a lightning beam from the public≤17/2× offer to the newly earned qualification ring. The losing settled frame removes the2× ring label and stakes and restores betting. These support identity/order, not exact animation interpolation or duration.

Private evidence locations remain under `research/evidence/catalog-comparison/lightning-partial/session-1/`. No session identifiers or endpoint credentials are reproduced here.

| Inspected artifact | SHA256 | Observation |
|---|---|---|
|`r2-placed-chip1.png`|`23f1790485febb3e788fdaa872696fb51f12f328176751de333ac939d146c43d`|Qualified$1,2×,fee$1,total$2,balance$998|
|`r2-placed-chip2.png`|`05beb1ae4af72a28e5cd4e8f18a744d1fdc42420ae3ef844a85ad1402495089d`|Adjacent qualified/ordinary$1 chips, limit tooltip,total$4,balance$996|
|`frames/00380.jpg`|`17531bf5ce70728189e55ee6ed81713ab9a60a9be8a6bf9dde8b64bae977cf29`|Public first-hand2× award→ring impact|
|`frames/00392.jpg`|`1683c9d2acf393a6b43240ff7f50bb956976a8622e0e5ffa3e40eeabab1def21`|First-hand ready;2× carry persists before purchase|
|`frames/00435.jpg`|`dd46bc940ace2cd573f82e44a4bc608f3879267dbf1017816a895b51b386f01b`|Transient limit feedback; chip transfer may still be arriving|
|`frames/00471.jpg`|`8e6e11999771d34bcba8a70cee3ac2168e2e6145014222b78b22fea8a5c8409c`|Public player10 decision with adjacent chip portions|
|`frames/00603.jpg`|`b0d354f7a1e886d5223a06cdcb7f2d24a71c4612008ea3b8c485184552a3ae04`|Loss, no2× label, TOTAL BET0, enabled REBET|
|`recording.json`|`ea546bf1ed84f1dcf1cb7f5d604dbc7673fd122cec82ede18ca9fefac970183e`|613 continuous timestamped normal-motion frames; all613 bytes independently rechecked against frame hashes|

The observed recording is variable-cadence, reduced-motion no-preference, passive iframe/CDN capture. Reported maximum gap0.64s rules out an exact constant-FPS/crispness claim. The source script SHA is `a626d25059f3adc0014f4128297db2a04729790d6c104541901df4a28f70f594`; its inferred policies remain separately labeled static evidence.

## Minimal mapping and layout

Keep one Main input target. The player buys total principal; automatic routing allocates a portion to Lightning. Do not add two independent bet-menu targets for those portions. Keep `b→m→Enter`, contextual decisions, `i` chip chooser and1–6 direct chip selection. Chip/focus movement does not debit; Enter acceptance does. Disabled placements retain their reason and no placement effect.

Use the labels **Principal**, **Lightning**, **Ordinary**, **Fee**, **Total** consistently. The existing `Main $2 / Lightning portion $1` can look additive or make ordinary Main seem$2. Instead display Lightning$1+Ordinary$1=Principal$2; Principal$2+Fee$2=Total$4. An `@2x` badge describes the frozen multiplier on qualified principal, not a promised payout. Color-independent words and distinct chip glyphs must remain present in every theme and NO_COLOR mode.

Reuse the current three-row full-width chip/message area as a stable stake strip immediately below the dealer/player stage. This avoids removing card rows at the minimum size or relying on the narrow right sidebar to fit all money. Preserve the existing22row layout budget4+4+8+3+3. At132×40 the expandable middle stage is26rows, leaving the same three-row strip. Derived strip geometry for an origin-zero terminal:

| Size | Strip area | Palette | Lightning region | Ordinary region | Fee/total/feedback |
|---|---|---|---|---|---|
|64×22|x0,y16,w64,h3|y16,w64|x0,y17,w32,h1|x32,y17,w32,h1|x0,y18,w64,h1|
|132×40|x0,y34,w132,h3|y34,w132|x0,y35,w66,h1|x66,y35,w66,h1|x0,y36,w132,h1|

Always derive these rectangles from the actual layout and frame origin; the numbers above are review anchors, not permanent click/effect coordinates. A compact example fits without wrap:

```text
1:$1 2:$2 3:$5 4:$25 5:$100 6:$500
● LIGHTNING $1.00 @2x            ○ ORDINARY $1.00
Fee $2.00 · Total $4.00 · Lightning limit reached
```

Wide presentation may expand the same adjacent identities into chip outlines inside the player target, provided it reserves their own space and retains the full-width exact amounts. The minimal initial implementation can use the same strip at both sizes: no extra independent renderer or card layout change is necessary. The strip must persist while cards arrive, decisions are active and dealer reveals. Do not let transient `message` updates replace all allocation/limit money.

Carry panel during betting: `Carry2x · Limit$1.00 · Left$0.00`, with explicit `Lightning limit reached` when an accepted above-limit book has ordinary principal and existing positive Lightning eligibility. This reproduces the observed second-chip boundary without claiming the browser tooltip appeared on every exact-limit placement. Zero eligibility is ordinary betting, not an error/limit-reached warning. Limit saturation does not disable a legal Main purchase; the excess is ordinary. The next score-dependent quote row remains a separate public offer, not current carry.

During a hand use **frozen round** principal, qualified amount, fee and multiplier rather than pending-book fields or the next carry. After settlement live Total becomes0; an independently captioned `Last Rn` receipt retains the consumed ordinary/qualified principal and fee. For the captured mixed loss, that receipt can truthfully show each typed portion lost with0return. The next panel says no carry/limit0. Do not display old2× as next carry or old$4 as current exposure. Beginning a new book suppresses historical on-target chips; historical receipts must remain explicitly labeled.

## Public information and impact stages

| Public transition | Native cue | Invariant |
|---|---|---|
|Main placement accepted|Short gold arrival at the exact changed Lightning/Ordinary region(s), stable amount afterward|Authoritative debit/routing already accepted; rejected placement/highlight has no cue|
|Second chip exceeds eligible limit|Ordinary chip arrival; persistent limit text beside fee/total|Qualified remains$1; fee becomes$2; no additional carry consumption or invented payout|
|Deal/card reveal|Reuse existing public card clock and localized card arrival|Faces/totals come only from public cards; hidden dealer remains anonymous|
|Public score offers|Offer labels may be shown once provided publicly; active score highlight uses visible player cards|No final-hand score/award highlight from private future cards; active offer is not earned carry|
|Public complete winning result earns carry|One offer-to-qualification impact, then stable new carry/limit label|Only after public result; do not derive new carry from a merely promising player total|
|Public losing mixed result|Once result/loss cue; retain labeled receipt; clear next carry|0gross,net-$4,one settlement; do not use winner-style payout cue|
|Resize/reduced motion|Cancel geometry-bound motion, recompute positions, retain money and public state|No rearming completed cues, duplicated debit, delayed disclosure or future face|

Use shared semantic GOLD/FELT/WHITE/MUTED colors and existing TachyonFX fade hooks. Keep effect identity game-owned and keyed by accepted placement sequence plus **portion kind**, or completed round plus result stage. Dealer/card effects already route through `app.cards.effects`; using the same manager is sufficient if keys are distinct. A single stable render helper returning the two portion rectangles avoids stale popup geometry. Never route a wager pulse to the whole player/dealer stage.

Minimal state addition is a placement sequence and accepted portion delta/intent, plus geometry returned by the strip renderer; pending/frozen/last-context amounts already exist or can be snapshotted at lifecycle transitions. Do not create a generic wager engine or modify financial settlement to support visual chips. Resize must discard active area-bound effects without resetting a consumed-effect identity. Below64×22 return to the explicit resize fallback and do not arm effects against stale rectangles.

## Meaningful checks for root integration

1. Both64×22/132×40, normal/reduced motion: exact two-$1 keyboard additions from real2×/$1carry. Menu/chip highlight leaves money unchanged; first acceptance shows Lightning1/Ordinary0/Fee1/Total2/$998; second shows Lightning1/Ordinary1/Fee2/Total4/$996. Check actual per-region Buffer text/styles, not only object fields.
2. Fee and qualified/ordinary identity remain visible through card reveal and Stand; dealer hidden face/private total and settled receipt stay absent until their public gates. Card focus and metadata remain readable after allocation-strip additions.
3. Limit feedback does not disable the ordinary second addition or turn the entire$2into qualified exposure. A no-carry book is ordinary with no false reached warning. Zero ordinary amount is explicitly0, not a fake second wager.
4. Reject insufficient-balance/minimum/limit/held-Enter attempts: balance, principal, fee, qualification, effect sequence and effect state unchanged; reason visible. Shared arrow navigation can repeat; transaction keys cannot.
5. Captured mixed loss yields one$4net loss and clears live exposure/carry. Last receipt retains consumed2×/$1qualified/$1ordinary/$2fee with round identity; new book cannot leak those historical chip amounts into current placement.
6. Real EffectManager and Buffer-color checks: accepted first/second additions arm only intended portion geometry; rejected placement has no effect; intermediate RGBs appear on visible chip text; expired/undo/restored receipt does not rearm. Resize during arrival/reveal cancels old effects, retains money and recalculates targets; undersize recovery stays public-safe. Reduced motion has identical final money with no FX.
7. Final packaged process evidence: explicitly set `NO_COLOR:""` for visual admission; retain text-only NO_COLOR captures separately. Observe current exact binary/fixture hashes and accepted placement→fresh hand→public cards→settlement→restored controls at both sizes. Tests/replay are not additional ordinary browser outcomes.

## Scope and open authority

Scoped capture is complete for the observed earning2×/$1eligibility and above-limit$2 mixed losing book. This document specifies its presentation mapping; implementation/focused tests/packaged visual admission are pending root's next candidate. Original quote probabilities, two-round native handoff, ordinary mixed winning/natural/push receipts, fractions/rounding and split/double/insurance/cancel/reload policies remain independently open. No allocation of winning gross between ordinary and qualified portions may be invented from this zero-return witness. Generic current formulas remain hypotheses where not ordinarily captured. PaperRNG/EDGE/onchain remain deferred.
