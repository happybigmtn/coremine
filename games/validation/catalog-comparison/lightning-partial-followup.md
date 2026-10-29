# Lightning Blackjack: ordinary above-limit allocation follow-up

One fresh ordinary demo session established the above-limit boundary: after earning **2× with $1 eligible principal**, placing **two $1 chips** created an accepted book of **$1 Main + $1 LightningMain + $2 LightningFee**. Each chip debited $2. The subsequent ordinary loss returned $0, left balance **$996**, cleared carry, and restored betting controls. The corresponding two-chip keyboard journey matches these amounts on the frozen terminal binary. This closes a narrow allocation/loss witness within **AUD-004**, not full Lightning Blackjack parity.

The [structured evidence report](lightning-partial-followup.json) contains receipt indices, hashes, requirement mappings, native checks, and unresolved questions. This supplements the [earlier full-qualified carry follow-up](lightning-carry-followup.md) and [eleven-game audit](report.md); their historical identities remain unchanged. Local issue: [Lightning Blackjack](../../../.scratch/edge-suite/issues/07-lightning-blackjack.md).

## Ordinary earn, place, resolve, and restore

The first hand began at $1,000 with $1 Main and $1 fee. AC/6C made soft 17; Stand against a dealer who drew 2S/4H/7D/2D/KD and busted at 25 returned $2. Balance returned to $1,000, and the actual result awarded 2× with $1 eligibility. This was a real newly earned state, not a restored token or fabricated carry.

The next hand used two separate $1 canvas additions, checked individually:

| State | Balance | Total debit | Principal | Fee | Qualified principal |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before placement | $1,000 | $0 | $0 | $0 | $0 |
| First $1 chip | $998 | $2 | $1 | $1 | $1 |
| Second $1 chip | $996 | $4 | $2 | $2 | $1 |
| Settled loss | $996 | $4 | $2 | $2 | Carry cleared |

Private network events **52/55** bind the submitted and accepted targets to a fresh round: Main1, LightningMain1, LightningFee2. Player 2C/8D made 10; the public Stand request is event **60**. Dealer KC/2H/3C/6H made 21. Resolved event **63** reports zero payout on all three portions and null multiplier/paidFee. Balance events **54/62** both show USD996. The visible settled scene shows TOTAL BET0 and enabled REBET; execution of that next rebet was not tested. Initial Game55 contains no hidden dealer card, and the fresh round identity was verified privately.

## Evidence and provenance

Active browser work used **one fresh owned profile and two ordinary hands**, stopping when the decisive witness was obtained. The bounds were ten active browser minutes and two fresh sessions. Actual game iframe/CDN traffic was recorded passively with normal service workers and reduced motion set to **no-preference**. Each click used the current canvas rectangle in the identified betting scene; readiness depended on visible debit, decisions, fresh responses, settlement, and restored controls. There was no outcome/session synthesis, debugger pause, or animation timing patch.

The continuous timestamped recording contains **613 SHA-verified frames over 69.86 seconds**, maximum observed frame gap 0.64 seconds, and zero dropped network events. Private source, screenshots, receipts, frames, and driver are under `research/evidence/catalog-comparison/lightning-partial/`. The independently captured actual CDN script `rngblackja.lightning.b946f860.js` hashes to **a626d25059f3adc0014f4128297db2a04729790d6c104541901df4a28f70f594**. Source/session identifiers remain in private evidence.

Installed **REA 6.2.0** schemas governed native process capture; newer 6.4 source documentation was not treated as installed capability. The companion browser supplied the canvas interaction that REA scenarios cannot express.

## Terminal comparison and remaining presentation gap

Two focused native process captures exited successfully without truncation: one $2 chip and the exact two-$1-chip journey. Together **32 rendered semantic checks pass**. The latter uses `1`, `b`, `m`, Enter, then another Enter to add the second chip, Space to deal, and `s` to stand. It visibly reproduces balance $1,000→$998→$996, active $2→$4, qualified principal capped at $1, fee $1→$2, and the final −$4 loss with carry cleared.

The frozen binary SHA is **1d25241be80c93a2dc9f77936a9a5bb0e660655e4f23c44d1415f044bad49e21**, distinct from the historical audit candidate. Fixture `ordinary-above-limit-mixed-loss-001.json` hashes to **7b71f27e342cfef83d31f1376248ae062857300f1d5a426731ba9ac2157bc6e9** and is bound before/after in both capture manifests. Owned process groups were verified cleaned; unrelated inaccessible `/proc` entries are preserved in manifest limitations. No Cargo campaign was run.

Current implementation locations are `src/lightning_blackjack/app.rs:83` for placement/qualification and `src/lightning_blackjack/ui.rs:153` for aggregate amounts. Evolution's second-chip screenshot shows **separate qualified $1 and ordinary $1 chip positions**, plus **“Lightning limit reached.”** The terminal displays aggregate Main $2 and Lightning portion $1. Financial behavior matches this witness; spatial chip separation and limit feedback remain a presentation adaptation/gap. Animation crispness was recorded but was not independently established by the financial text checks.

## Completion boundaries and next evidence

| Workstream | State |
| --- | --- |
| Capture | Scoped ordinary earn→above-limit spend/loss chain complete. |
| Specification | Evidence-linked addendum complete; owning specification/ledger unchanged. |
| Terminal validation | Focused two-chip placement and loss replay pass on the identified binary. Prior carry initializes from the real receipt; continuous native earn→spend handoff and full packaged admission remain pending. |
| Engine integration | Deferred; no PaperRNG, EDGE, or onchain authority implemented here. |

This observes one $2/$1-limit book at 2× with a hard-10 Stand loss. It does not establish mixed winning/natural/push payouts, other fractions or rounding, split/double/insurance, cancel/rebet/reload behavior, quote probabilities, or house edge. The next decisive ordinary witness would be a mixed winning receipt; the source chip-region distinction also needs a deliberate terminal equivalent and verification.

Root can integrate the sanitized fixture and scoped case facts for `lbj.lightning.carry.stake-above-limit`, `mixed-main-and-lightning`, `multiplied-loss`, and `loss-reset`, retaining these limits. This independent slice changed no source, Cargo files, existing ledgers, or Git state.
