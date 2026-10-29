# Ordinary Baccarat cap-to-settlement followup — bounded failure

This campaign obtained no submitted ordinary wager or fresh settled round. It does **not** close AUD-008. No replay fixture is supplied: converting a failed placement into a settled book would invent evidence. The previous coefficient/minimum-filter analysis remains static evidence, separately bound in [the cap/coordinator review](baccarat-cap-coordinator-review.md).

One dedicated profile was used on CDP9357, with a hard eight-minute action deadline at **2026-10-13 06:07:43 UTC** and a three-paid-round ceiling. Zero paid rounds occurred. The final game input was at **06:07:34.885 UTC**; no later wager or deal input was queued. Browser/driver cleanup followed separately, and the owned port was verified closed. A short-lived initial browser launcher failed before CDP connected; the same profile was resumed under a persistent shell session.

## Actual observations

The official launcher opened mobile-game popup targets. Two waits on the original page's iframe expired. An actual rendered ordinary hall was visible, including Commission A with 51 previous hands. Attached default Playwright/Runtime contexts exposed blank or loading documents; enumerating existing Runtime contexts found a live context19 with the actual roles and hall text. Read-only inspection did not replace game state or provider timing.

The companion resumed the inactivity-paused hall and joined A. The joined-table screenshot exposed Player, Banker, Tie, Player Pair, Banker Pair, Perfect Pair, Either Pair and both Bonus spots. The exact captured `GameSetup` was version `14.20260907.160426-98c165e0`: A had **149 cards left**, 51 previous hands, Perfect Pair minimum50c/maximum$100 and coefficient **0.5**. The earlier A67/72-card/0.2 setup is a different campaign. Neither previous hand count nor the word “aged” establishes the current coefficient.

A single intended $1 Player click used the current canvas `{x:0,y:79,width:1440,height:810}` and wrapper iframe offset `{x:0,y:45}`, producing outer-page coordinate **(403.2,666.7)** in the observed joined A51 scene. The subsequent actual DOM still showed **balance$1,000 / total bet$0**. Target identity was therefore not confirmed by a reservation or submitted spot. No Perfect Pair click or DEAL followed. An immediate click being missed by frame-driven input is a possible driver issue; this campaign does not prove its cause.

`GameSetup` was retained at event68 in `continuation/network.json` and independently present at event28 in `submitted-network.json`. The latter filename is a collector filename, **not evidence of a submitted wager**. No `PlayGame` or fresh `GameResult` exists in these records. There is no principal debit, clipped effective stake, payout, round net, or post-round control restoration to report.

## Provenance and limitations

Private evidence is under `research/evidence/catalog-comparison/baccarat-cap-settlement/`; `evidence-index.json` binds retained artifacts by SHA256. Three recorder segments retain **255 timestamped JPEG frames**, normal-motion preference `no-preference`, passive Network/screencast observation and read-only context inspection. They are separate continuous segments with attachment/launch gaps, not an uninterrupted complete game journey. Provider RNG, outcomes and timers were never patched.

Installed REA **6.2.0** input schemas were read separately from source documentation **6.4.0**. Exact installed schema source hashes and an input JSON Schema projection are retained; unrepresentable transforms in the projection are explicitly marked. The installed action schema has no coordinate-click action. Installed `inspect_web_page` and `capture_web_screenshot` successfully captured the launcher; **REA actual-iframe inspection was not executed in this campaign**. The later actual iframe/game state comes from the companion CDP driver. Do not inherit another campaign's iframe-schema rejection here.

No CDN body was captured in this campaign: new mobile-game targets loaded before the companion attached to the matching target. This is an explicit actual-script attachment gap, even though prior campaigns have original CDN bytes. It prevents any claim that this run independently reproduced the complete iframe/CDN acquisition requirement. All launch, context and no-debit failures are retained. No failed run was replaced by a synthetic success.

## Completion states

| State | Result |
| --- | --- |
| Capture | Partial ordinary hall/join/configuration; cap-to-submission-to-settlement witness absent |
| Specification | Existing static coefficient/minimum-filter finding retained; no new settlement closure |
| Terminal validation | Not run or modified by this capture campaign |
| Engine integration | Deferred; no PaperRNG/economics/onchain changes |

The next qualifying witness still needs independently confirmed spot amounts, actual serialized submitted book, a matching fresh result, exact gross/net/balance and restored controls. A minimum-compliant Perfect Pair clip is preferable to the prior below-minimum Player Pair preview. Before another bounded run, fix popup target selection and explicitly select the live game context, with passive collection armed on that target before launch; validate native pointer timing without altering provider timing. This report does not authorize expanding the browser budget or exploring the twelve-shoe coordinator.
