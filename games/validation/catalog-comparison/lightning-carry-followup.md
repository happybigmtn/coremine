# Lightning Blackjack carry follow-up — AUD-004

**Two new ordinary earn→spend chains are captured: a full-qualified 5× loss and a full-qualified 2× win. Both spend hands match focused keyboard/native replays.** This advances the core carry evidence; full Lightning Blackjack parity and the broader AUD-004 coverage remain incomplete. The historical eleven-game audit and its candidate were not changed.

The [structured follow-up](lightning-carry-followup.json) binds actual receipts, scene coordinates, balances, source bytes, timestamped frames, sanitized projections, requirements and native checks. Raw evidence is private under `research/evidence/catalog-comparison/lightning-carry/`.

## Ordinary evidence

The historical browser on port 9333 was no longer running, so its earned 6× state was not recreated. Two fresh ordinary sessions used an owned Chromium profile/CDP port, native product launch, actual game iframe and one continuously attached frame per session. Investigation stopped after eight total hands, within the 15-minute/three-session ceiling; no third session or further outcome search was needed.

| Ordinary hand | Earned carry from preceding hand | Accepted spend targets | Debit | Public Stand outcome | Gross | Final balance | Next carry |
|---|---|---|---:|---|---:|---:|---|
| Session 1, round 4 | Round 3: Main $1 + fee $1 wins with 20, gross $2; awards 5× / eligible $1 | LightningMain $1 + LightningFee $1; no ordinary Main portion | $2, $996→$994 | QD/8C = 18; dealer TC/4S/5H = 19; loss | $0 | $994 | Multiplier/paidFee null; no qualified carry |
| Session 2, round 4 | Round 3: Main $1 + fee $1 wins with 13 against dealer bust, gross $2; awards 2× / eligible $1 | LightningMain $1 + LightningFee $1; no ordinary Main portion | $2, $996→$994 | KC/QS = 20; dealer 5H/TH/JS = 25; win | $3 | $997 | New 6× / eligible $1 |

The positive receipt returns **$1 principal + $2 multiplied profit**. After the separate $1 fee, that hand’s net is **+$1**. The 5× loss returns neither principal nor fee and has net **−$2**. These observations apply to fully qualified $1 standard hands; they do not establish partial allocation, naturals, split/double, pushes, other stake sizes or every multiplier value.

Each session’s raw network indices are independently bound: earn `PlaceBets/Game/Resolved` **64/67/75**; spend **87/90/102**; Stand **99**; balance receipts **89/101**. Receipt 90 accepts the intended typed targets, carries the preceding multiplier/paidFee, and has an empty hidden-dealer field. Fresh spend-round identity differs from the preceding round privately. Final balance receipts and visible enabled REBET agree; the loss shows TOTAL BET $0, and the win shows LAST WIN $3.

Each placement uses its current actual canvas rectangle and betting scene, then checks the expected $2 debit and displayed total before commitment. Accepted target identity is independently checked in the Game receipt. Readiness follows loading state, enabled controls, public decision availability, fresh Game/Resolved and final money/restored controls. A 100ms pointer hold represents the native click; there are no guessed round-duration waits.

The ordinary baselines use `reduced_motion=no-preference`, normal service workers, passive CDP network/screencast recording, and no debugger pause, V8 coverage instrumentation, fabricated request or outcome replacement. **2,041 timestamped frames** are retained, with every frame SHA checked. Variable cadence and actual gaps remain in the JSON; this is not a fixed-FPS movie. Screenshots confirm the board’s 5× marker, placed $1 chip at that marker, and later 6× marker/restored REBET.

Both sessions independently captured the actual game script `rngblackja.lightning.b946f860.js`, SHA-256 `a626d25059f3adc0014f4128297db2a04729790d6c104541901df4a28f70f594`. No network events were dropped. Four different six-quote arrays appear across the eight ordinary hands: `[2,2,3,4,5,6]`, `[2,3,4,5,6,8]`, `[2,3,4,5,8,12]`, and `[2,4,5,6,10,15]`. The last array is the prior observed sample, not a fixed Evolution quote policy. Eight hands provide no quote-distribution or RTP estimate.

## Native comparison and custody

Sanitized ordinary projections are retained privately as:

- `ordinary-carried-five-loss-001.json`, SHA `294c84a204af6ca330cad694a8a0618f2224952b0cd653229ec693cfd10d7057`.
- `ordinary-carried-two-win-001.json`, SHA `40e35488e9cc310af4dc39ad6321d2efa5160a3fe16b9785a15f10885326afb3`.

The focused replay uses a frozen copy of root’s newer binary SHA `788a6f34a551e56c161bd7552289fbfd9eb1140e4aa5c513d8fda4d59215f14c`. This is separate from the historical audit binary `32cda6a4…2825`, and is **not** a new full-suite admission. No Cargo campaign was run here.

Installed REA **6.2.0** directly captures two normal-motion keyboard journeys: `b → m → Enter`, Space, `s`, then quit. Both exit 0 without truncation, with owned-process cleanup verified. Explicit filesystem observations bind the corresponding fixture SHA before and after execution. Twenty focused rendered checks pass: placed balance/active/qualified portion and final balance, gross, net, fee row, result and new carry/eligibility.

The loss replay shows balance $994, returned $0, net −$2, Carry 1× / eligibility $0. The winning replay shows balance $997, returned $3, net +$1, Carry 6× / eligibility $1. `src/lightning_blackjack/rules.rs` already matches these standard/full-qualified settlement branches; no source change was necessary for these two facts. The terminal represents typed LightningMain as Main with a separate qualified Lightning portion, a presentation adaptation.

**These are spend-hand replays initialized with carry from the preceding actual receipt.** A continuous native earn→spend handoff is still unvalidated; a successful single-hand replay must not be described as that full journey. Exact animation timing/crispness and overlap/cancellation parity also remain open despite continuous ordinary frames and staged native motion.

Initial native attempts incorrectly supplied the normalized manifest’s `executable_sha256` as a scenario input. Installed 6.2 rejected that unknown argument before launching; both failure envelopes remain retained. Corrected v2 scenarios omit the field, freeze/check the actual executable externally, and pass. Newer 6.4 source documentation was not substituted for installed schemas, and no REA webpage inspection was mixed into these ordinary baselines.

## Requirements and remaining work

The structured mapping supplies new evidence for `lbj.lightning.carry.stake-at-limit`, `multiplied-loss`, `loss-reset`, `multiplied-win`, `next-limit`, and score-dependent earning. Each link is limited to its observed amount, multiplier and hand. Existing ledgers/specifications were intentionally not edited; root remains the sole source/Git writer.

| Completion boundary | Follow-up state |
|---|---|
| Capture | Two complete ordinary full-qualified earn→spend chains; 5× loss and 2× positive payout verified. |
| Specification | This evidence-linked addendum is ready; broader policy and main pack remain partial. |
| Terminal validation | Two fixture-byte-bound keyboard replays and 20 checks pass on the frozen newer binary; continuous native handoff/full package admission pending. |
| Engine integration | Deferred; no PaperRNG, EDGE or onchain authority. |

Next, root can integrate the sanitized fixtures and focused case links under [the Lightning Blackjack local issue](../../../.scratch/edge-suite/issues/07-lightning-blackjack.md), admit their input hashes, and verify a continuous native earn→spend journey. The next ordinary slice should cover stake below/above the prior eligible limit and accepted Main/LightningMain splitting. Naturals, pushes, split/double/insurance, cancel/rebet/reload persistence, exact 6× spending and quote probabilities remain open. The broader eleven-game implementation goal remains incomplete.
