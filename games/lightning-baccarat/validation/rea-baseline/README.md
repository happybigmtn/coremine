# Lightning Baccarat: REA motion, timing, layout and sound baseline (2026-10-21)

An independent REA campaign against the live public demo of the reference, First Person Lightning
Baccarat (table `rnglbaccarat0001`, game bundle `rngbaccara.lightning.1a55c8c0.js`), following the
games playbook §2 step 1 and the American Roulette precedent (CM-36 for motion, timing and sound,
CM-40 for the still picture). The findings, written for the designer's brief and the spec, are in
[`research/games-local/lightning-baccarat-rea.md`](../../../../research/games-local/lightning-baccarat-rea.md).
This directory holds the machine-readable results and the tools exactly as run.

Status, kept separate as REA.md requires: **captured** (82 timed rounds, the surfaces below) and
**specified** (the frozen bands in [`../cadence-bands.json`](../cadence-bands.json)). Nothing is
implemented, qualified or visually accepted here.

| File | What it is |
| --- | --- |
| [`../cadence-bands.json`](../cadence-bands.json) | The frozen cadence bands: every beat's observed range for the one offered Playback Rate, per device, with its anchor, kind, tolerance and the configured value where the live camera manager states one |
| [`distributions.json`](distributions.json) | n, min, p10, median, p90, max, mean, sd for every beat and branch |
| [`rejected-rounds.jsonl`](rejected-rounds.jsonl) | The rounds whose reconstructed hand (or Lightning list) fails admission, with reasons (LB-CX) |
| [`rounds.jsonl`](rounds.jsonl) | One record per timed round (82): DOM beats, camera targets, Lightning cards and multipliers, dealt cards per hand, reveals, strike, result, credit, bets open |
| [`scene-facts.json`](scene-facts.json) | The live scene's parameters at 1440×900 and 390×844: camera rig and every named camera target with its flight durations, lights, shadow generator, image processing, glow layer, materials (class and parameters only) and mesh-name groups |
| [`evidence-index.json`](evidence-index.json) | Sanitized index of every retained private capture file (path, bytes, SHA-256) and every session (device, rounds, the game's own rAF frame-interval percentiles) |
| [`tools/`](tools) | Capture drivers and analysis scripts as run (adapted from CM-36's) |

The captures are private and gitignored under `research/evidence/games-lightning-baccarat-rea/`
(about 590 MB, hashed in its `MANIFEST.sha256` SHA-256 `a515dbb9…50a1`: screencasts, null-sink audio, observer logs, stills, the captured bundle and sound config);
a copy sits at the same path in the canonical checkout `/home/r/Projects/edge`. The SHA-256 of every
non-session resource the reference loaded is in
[`research/games-local/lightning-baccarat-reference-resources.json`](../../../../research/games-local/lightning-baccarat-reference-resources.json),
in the format `scripts/check-reference-assets --index` reads.

## Identity

| Item | Value |
| --- | --- |
| Reference build | `rngbaccara.lightning.1a55c8c0.js` SHA-256 `1e00e4ac0c3489d360e5a74cf270ef933aca848afaae96f32921239e72f51860` (866,502 bytes); `commons.rng.c32885cc.js` `b249e4d171862dab8a117db22da50c49ff9bae17098ff6ecda78ec60735e370c`; sound config `evo-baccarat-lightning-rng/ecasOptions.json` version 6.3.1 (built 2026-10-19), SHA-256 prefix `91e014c2a89b`; Babylon.js 9.6.2, WebGL2 |
| Not the 2026-10-12 build | the repo's earlier capture (`games/lightning-baccarat/manifest.json`) analysed `rngbaccara.lightning.8e52a51b.js` (865,976 bytes); this campaign's numbers are for the newer bundle |
| REA | `rea-agents` 6.5.0, catalog 153 CLI / 207 MCP / 6 prompts, tools digest `805433f17bb4f709558ff20c04f96fe561fca2938fd0f459b1f8cc0f6b438ded`, combined catalog digest `405725e736ec8dc8483435b970acbf20f9f26b9f1fd25203b992f5ab4cd2a4f4` (MCP `binary_session`, this session) |
| REA Evidence | `analyze_javascript_application` on the game bundle (selected source; commons inventoried, not analysed): `ev_fcf6022d828722827c0f7b6501b3ea639e36da10c6f589411dddfc25cdb33966` (summary view) of parent `ev_0b34dad082cec91e5e9488dc1c3d17f0f7d8a1a471d1d9e33eb1223f019400c1`: 457 modules, 243,109 AST nodes, 0 parse failures, semantic graph partial (60,000-node ceiling) |
| Browser | Chromium 152.0.7977.82 (Arch) started directly (`/usr/lib/chromium/chromium`, not the desktop wrapper, which forces a 1.25 device scale), `--headless=new`, ANGLE Vulkan 1.4.341 on the NVIDIA RTX 3080; own profiles under `~/.cache/edge-tmp/lb-rea/`; CDP ports 9563 (desktop) and 9564 (phone) |
| Audio | each browser played into the private PulseAudio null sink `lb_rea_sink` (`PULSE_SINK`, never `pactl move-sink-input`), recorded from its monitor with wall-clock packet stamps; the sink was unloaded at the end |
| Machine load | the workstation ran other agents' captures and a live farm: load average 25–113 on 20 cores. The game's own rAF interval had a median of 32–46 ms (p90 100–158 ms) in the timed sessions, against 16.7–19 ms in the first exploratory rounds (`evidence-index.json`). Game timers are wall-clock based, so durations hold, but every beat carries this sampling jitter and occasional stalls |

## Method

- **Entry** (`tools/launch.mjs`): product page, consent and age gates, "Launch game"; the demo opens
  in the `/mobile-game/` tab with the 45 px "CLOSE GAME" wrapper bar. The launcher no longer pauses
  new targets (`waitForDebuggerOnStart: false`): with the CM-36 setting the game frame stayed paused
  after the launcher detached and the load failed ("Something went wrong during loading the game",
  `raw/launch-desktop/peek4.png`). It waits for a canvas in the nested application document.
- **Sessions expire** about 20 minutes after launch ("SESSION EXPIRED", `raw/test-c0/error-r1.png`),
  so captures are chunks of 12–18 rounds, each after a fresh public launch (`tools/campaign.sh`,
  `tools/portrait.sh`).
- **Inputs** (`tools/rounds.mjs`): native CDP mouse (desktop) or touch (phone) at page coordinates
  measured from this campaign's own betting stills, each logged with its epoch time. Book: the $1 chip
  on all five spots (Player, Banker, Tie, P Pair, B Pair; $6.00 with the 20% fee) in round 1, REBET
  then DEAL afterwards. Commit = the DEAL press.
- **Observer** (`tools/observer.js`), injected read-only into the game document: every animation frame
  the wallet texts and the DEAL label; every third frame each visible `data-role`'s effective opacity,
  box and short text, on change only. Through the canvas's React fiber it reads the 3D game object
  (`Overlay3DComponent.game`) and samples, without calling anything that changes state, the active
  ArcRotateCamera pose every frame, the camera manager's named target (`a>b` while flying), and every
  third frame the absolute position of each live card, tombstone, multiplier and lightning mesh. Card
  meshes carry their identity in their names (`card-8C-back-…`), so the dealt hands, the Lightning cards
  and their multipliers are read from the scene, not from pixels.
- **Phone emulation**: a second browser started at device scale 3 with an Android Chrome user agent and
  touch events; each driver re-applies `METRICS=390,844,3,1` for as long as its CDP session stays
  attached (the override ends with the session that set it; without it the viewport fell to 130×281 CSS
  px and taps missed, `raw/portrait-launch/tap-test.png`).
- **Music**: the reference plays a looping background bed (`lightningBackground`, music bus). The
  `desktop-nomusic-c1` session muted only the Music bus in the reference's own Settings
  (`raw/desktop-nomusic-c1/settings-music.png`); the Sound rows come from it.
- **Analysis**: `tools/analyse.py` (beats per round), `tools/audio.py` (spectral-flux onsets),
  `tools/freeze.py` (bands), `tools/render.py` (the table below), `tools/index.py` (indexes; it deletes
  session response bodies, which carry the demo token), `tools/check_cadence.py` (fixture check).

### REA capability use

| Question | Capability (REA 6.5.0) | Result | Limitation / reason |
| --- | --- | --- | --- |
| Which REA is this? | `binary_session` (MCP) | executed: version and digests above | — |
| What is in the game bundle? | `analyze_javascript_application`, `detail: summary` | executed, 457 modules, no parse failures | semantic graph partial; camera poses are not bundle literals (they come from `.babylon` helper data), so the live camera manager was read instead |
| Drive canvas input and record motion | `capture_browser_scenario` | available, not used | no coordinate, touch or video action in 6.5.0; a companion CDP driver with an attributable input log was used, as REA.md prescribes and CM-36 did |
| Read the game frame's DOM and scene | `inspect_web_page`, `observe_web_session` | available, not used | the game runs in a nested frame of a cross-origin frame (CM-36 recorded `attach_limited`); the read-only companion observer reads it |
| Matched-frame comparison | `compare_web_screenshots` | not used | no EDGE implementation exists yet to compare against; CM-24 owns visual acceptance |

### Sessions

| Session | Device | Rounds | Notes |
| --- | --- | --- | --- |
| `desktop-c1`, `desktop-c2` | 1440×900 | 18 + 18 | music on; from c2 round 11 the shoe passed 312 cards and REBET placed $5.04 (both Pair bets clipped to $0.60) |
| `desktop-nomusic-c1` | 1440×900 | 14 | Music bus muted; the Sound rows |
| `small-1024` | 1024×768 | 6 | layout and a timing cross-check |
| `portrait-c1`, `portrait3-c1` | 390×844 DPR 3, touch | 14 + 12 | `portrait-c1/r12` excluded: REBET returned 49 s after the commit (a stall) |
| `aborted-portrait-c2-camera-stuck` | 390×844 | 0 of 3 | the scene stayed framed for another viewport after the emulation switch; kept, not counted |
| `explore-round1…5`, `explore` | 1440×900 | — | first rounds, stills, role and scene dumps |
| `surfaces-desktop` | 1440×900 | — | hover, placement, limits, keys, free hand, help (`s1…s6`) |

## The frozen bands

A beat passes when it falls inside [min − tolerance, max + tolerance] of its row: 50 ms for DOM
beats, 100 ms for scene beats, 150 ms for audio. Anchors: **commit** is the DEAL press; **duration**
rows are differences inside one round; Sound rows are measured from the named visual beat. Branches:
`cards4/5/6` (table cards dealt), `lightning1…5` (Lightning cards drawn), `matched/unmatched` (whether
any dealt card matched a Lightning card). The reference offers one Playback Rate (see the research
document), so there is one profile, `normal`. **Admission** (LB-CX, 2026-10-22, Codex d2511838):
hand-dependent beats (landings, reveals, third cards, strike, result after the last reveal, the deal
interval) and the `cards*`/`matched`/`unmatched` branches read only rounds whose reconstructed hand
passes `validate_hand` in `tools/freeze.py` (opening sides P, B, P, B; 2–3 cards a hand; table cards
= 4 + third cards; Baccarat totals and winner consistent; no table card carrying a Lightning card id;
and, from LB-CX3 (Codex c447b6ae), a shape the Rust dealer deals: a two-card 8 or 9 ends the coup, the
Player draws on 0–5 and stands on 6–7, the Banker follows its table, `src/baccarat/rules.rs` `deal` and
`banker_draw`). The Python check is a mirror of the Rust rule, compared with Rust over all 2,200 hand
shapes (`tools/third-card-shapes.json`, written and checked by `tests/lightning_baccarat_rea_admission.rs`,
which also replays every round of `rounds.jsonl` through `deal` and requires each one it cannot deal to
be listed as rejected). Five rounds fail: desktop-c2 r16 and r18, desktop-nomusic-c1 r12 and
portrait-c1 r13 (Player 5C 8C = 3 stood against Banker 6D 9H = 5: the Player must draw) for hand beats
and branches only, and portrait-c1 r11 (excluded entirely: its table absorbed three Lightning cards). They are listed with
reasons in [`rejected-rounds.jsonl`](rejected-rounds.jsonl); no recovery was possible on this host
(the private captures are on the REA host only). `lightning_per_card_interval` is the mean
first-to-first interval between successive Lightning cards; `lightning_settle_duration` is the mean
per-card settle (settled − first). Sound rows are carried from the 2026-10-21 freeze unrecomputed
(their `audio-*.jsonl` inputs are on the REA host). Median [min–max] n, in ms:

<!-- generated by tools/render.py from ../cadence-bands.json -->
| Cue | Beat (anchor) | Branch | Desktop 1440x900 | Phone portrait 390x844 | Desktop 1024x768 |
|---|---|---|---|---|---|
| Commit | hud_out_start (commit) | all | 910 [349–1271] 28 | 506 [355–1335] 8 | 929 [688–1551] 3 |
| Commit | hud_out_end (commit) | all | 1267 [854–1782] 50 | 1054 [531–1895] 24 | 1196 [917–2178] 6 |
| Commit | roads_out_end (commit) | all | 1267 [854–1782] 50 | — | — |
| Lightning cards | lightning_first (commit) | all | 1108 [735–1782] 50 | 996 [531–1796] 24 | 1070 [688–1551] 6 |
| Lightning cards | lightning_last_settled (commit) | all | 2372 [1385–3403] 50 | 3364 [2264–4324] 24 | 2134 [1856–3400] 6 |
| Lightning cards | lightning_last_settled (commit) | lightning2 | 1885 [1556–2160] 8 | 2683 [2264–3009] 5 | — |
| Lightning cards | lightning_last_settled (commit) | lightning3 | 2225 [2062–2942] 17 | 3459 [2904–3984] 5 | — |
| Lightning cards | lightning_last_settled (commit) | lightning4 | 2523 [2039–3176] 18 | 3412 [2920–3953] 8 | 2521 [2179–3400] 3 |
| Lightning cards | lightning_last_settled (commit) | lightning5 | 2954 [2698–3403] 5 | 3789 [3214–4324] 5 | — |
| Lightning cards | lightning_last_settled (commit) | matched | 2526 [1385–3403] 18 | 3664 [2685–3953] 6 | — |
| Lightning cards | lightning_last_settled (commit) | unmatched | 2197 [1556–3176] 29 | 3175 [2264–4324] 17 | 2090 [1856–2521] 5 |
| Lightning cards | lightning_reveal_duration (duration) | all | 1276 [300–2393] 50 | 2342 [1545–2877] 24 | 1242 [723–1849] 6 |
| Lightning cards | lightning_reveal_duration (duration) | lightning2 | 840 [704–1143] 8 | 1733 [1545–2026] 5 | — |
| Lightning cards | lightning_reveal_duration (duration) | lightning3 | 1209 [1016–1526] 17 | 2063 [1959–2649] 5 | — |
| Lightning cards | lightning_reveal_duration (duration) | lightning4 | 1348 [1073–1621] 18 | 2416 [2098–2700] 8 | 1491 [1324–1849] 3 |
| Lightning cards | lightning_reveal_duration (duration) | lightning5 | 1550 [1506–2393] 5 | 2835 [2502–2877] 5 | — |
| Lightning cards | lightning_reveal_duration (duration) | matched | 1319 [300–2393] 18 | 2593 [2026–2877] 6 | — |
| Lightning cards | lightning_reveal_duration (duration) | unmatched | 1209 [465–1811] 29 | 2098 [1545–2843] 17 | 1161 [723–1491] 5 |
| Lightning cards | lightning_per_card_interval (duration) | all | 243 [0–771] 48 | 219 [0–374] 23 | 216 [0–373] 6 |
| Lightning cards | lightning_settle_duration (duration) | all | 577 [300–733] 50 | 2061 [1545–2466] 24 | 596 [362–650] 6 |
| Lightning cards | lightning_first_after_hud_out (duration) | all | 0 [-771–0] 50 | 0 [-560–273] 24 | -114 [-627–0] 6 |
| Deal | deal_after_lightning (duration) | all | 0 [0–441] 50 | 50 [0–441] 24 | 0 [0–184] 6 |
| Camera to dealing | cam_dealing_start (commit) | all | 2213 [1385–3309] 50 | 2214 [1280–3027] 24 | 2089 [1890–3326] 6 |
| Camera to dealing | cam_dealing_start (commit) | lightning2 | 1862 [1570–2175] 8 | 1478 [1280–1878] 5 | — |
| Camera to dealing | cam_dealing_start (commit) | lightning3 | 2185 [2016–2931] 17 | 2139 [1824–2720] 5 | — |
| Camera to dealing | cam_dealing_start (commit) | lightning4 | 2480 [1939–3176] 18 | 2398 [1942–2804] 8 | 2444 [2150–3326] 3 |
| Camera to dealing | cam_dealing_start (commit) | lightning5 | 3015 [2698–3309] 5 | 2751 [2156–3027] 5 | — |
| Camera to dealing | cam_dealing_start (commit) | matched | 2500 [1385–3309] 18 | 2640 [1478–2804] 6 | — |
| Camera to dealing | cam_dealing_start (commit) | unmatched | 2175 [1570–3176] 29 | 2139 [1280–3027] 17 | 2028 [1890–2444] 5 |
| Camera to dealing | cam_dealing_end (commit) | all | 4384 [3535–5386] 50 | 3319 [2328–4195] 24 | 4247 [3988–5487] 6 |
| Camera to dealing | cam_dealing_duration (duration) | all | 2093 [2031–2372] 50 | 1096 [1022–1365] 24 | 2110 [2036–2261] 6 |
| Deal | deal_first_card (commit) | all | 2372 [1385–3403] 50 | 3429 [2391–4324] 24 | 2134 [1940–3400] 6 |
| Deal | land_p1 (commit) | all | 2856 [1966–4173] 47 | 3930 [2953–4971] 23 | 2862 [2446–3893] 6 |
| Deal | land_b1 (commit) | all | 3432 [2566–4636] 47 | 4261 [3266–5239] 23 | 3207 [2946–4419] 6 |
| Deal | land_p2 (commit) | all | 3917 [3073–5092] 47 | 4694 [3661–5597] 23 | 3675 [3357–5038] 6 |
| Deal | land_b2 (commit) | all | 4303 [3414–5593] 47 | 4990 [3849–5805] 23 | 4176 [3625–5541] 6 |
| Deal | deal_card_interval (duration) | all | 458 [379–569] 47 | 328 [278–495] 23 | 421 [391–549] 6 |
| Reveal | reveal_p1 (commit) | all | 4480 [3520–5593] 46 | 5286 [4092–6168] 22 | 4289 [3837–4627] 5 |
| Reveal | reveal_p2 (commit) | all | 5051 [3875–6227] 43 | 5656 [4611–7138] 23 | 5047 [4168–6473] 6 |
| Reveal | reveal_b1 (commit) | all | 5664 [4458–7703] 47 | 6623 [5138–7890] 23 | 5690 [4617–7076] 6 |
| Reveal | reveal_b2 (commit) | all | 6221 [5084–8421] 42 | 6653 [3951–8566] 23 | 6330 [5051–8700] 6 |
| Reveal | reveal_p1_after_land_b2 (duration) | all | 154 [0–563] 46 | 209 [0–382] 22 | 184 [0–565] 5 |
| Reveal | reveal_interval (duration) | all | 585 [437–961] 41 | 534 [-82–886] 22 | 570 [405–724] 5 |
| Third card | land_third_player (commit) | all | 7569 [6406–9419] 25 | 7850 [6397–9372] 10 | 7158 [6868–7684] 3 |
| Third card | reveal_third_player (commit) | all | 7946 [6746–10169] 25 | 7494 [6911–9670] 9 | 7643 [6988–7951] 3 |
| Third card | land_third_banker (commit) | all | 7828 [5797–9911] 18 | 8036 [6625–9734] 8 | — |
| Third card | reveal_third_banker (commit) | all | 8498 [5973–10500] 18 | 8158 [7164–10848] 8 | — |
| Third card | third_after_reveal_b2 (duration) | all | 1018 [649–1451] 26 | 884 [341–3399] 12 | 868 [812–1058] 3 |
| Lightning strike | strike (commit) | all | 6400 [5344–8644] 18 | 7065 [6463–8841] 6 | — |
| Lightning strike | strike (commit) | cards4 | 6724 [5641–8141] 8 | — | — |
| Lightning strike | strike (commit) | cards5 | 5850 [5571–6962] 5 | — | — |
| Lightning strike | strike (commit) | cards6 | 6469 [5344–8644] 5 | 7138 [6992–7397] 3 | — |
| Lightning strike | strike (commit) | matched | 6400 [5344–8644] 18 | 7065 [6463–8841] 6 | — |
| Result | result_banner (commit) | all | 8264 [6252–11033] 50 | 8370 [6116–11171] 24 | 8058 [5484–9535] 6 |
| Result | result_banner (commit) | cards4 | 6754 [6252–8808] 19 | 7035 [6116–8439] 11 | 7197 [5484–9535] 3 |
| Result | result_banner (commit) | cards5 | 8071 [6421–10694] 13 | 9288 [7691–9994] 6 | — |
| Result | result_banner (commit) | cards6 | 9316 [7934–11033] 15 | 9412 [8359–11171] 6 | — |
| Result | result_banner (commit) | matched | 8681 [6875–11033] 18 | 9774 [8381–11171] 6 | — |
| Result | result_banner (commit) | unmatched | 7395 [6252–9399] 29 | 7753 [6116–10155] 17 | 7678 [5484–8882] 5 |
| Result | result_after_last_reveal (duration) | all | 560 [261–2033] 47 | 497 [190–2087] 23 | 586 [404–884] 6 |
| Result | result_after_last_reveal (duration) | cards4 | 733 [286–2033] 19 | 432 [190–900] 11 | 835 [433–884] 3 |
| Result | result_after_last_reveal (duration) | cards5 | 540 [261–1138] 13 | 518 [406–2087] 6 | — |
| Result | result_after_last_reveal (duration) | cards6 | 533 [306–1652] 15 | 838 [323–1175] 6 | — |
| Result | result_after_last_reveal (duration) | matched | 946 [261–2033] 18 | 644 [323–2087] 6 | — |
| Result | result_after_last_reveal (duration) | unmatched | 453 [286–1187] 29 | 450 [190–1175] 17 | 482 [404–884] 5 |
| Result | banner_full (commit) | all | 8772 [6861–12139] 50 | 8904 [6573–11811] 24 | 8674 [6039–10365] 6 |
| Credit | credit_after_result (duration) | all | 1786 [1166–2003] 42 | 1795 [1528–2197] 12 | 1828 [1569–1956] 6 |
| Credit | credit_after_result (duration) | cards4 | 1788 [1356–1929] 15 | 1795 [1724–2197] 6 | 1808 [1569–1848] 3 |
| Credit | credit_after_result (duration) | cards5 | 1743 [1166–1923] 12 | 1717 [1528–1999] 4 | — |
| Credit | credit_after_result (duration) | cards6 | 1798 [1415–2003] 14 | — | — |
| Credit | credit_after_result (duration) | matched | 1803 [1166–1871] 15 | — | — |
| Credit | credit_after_result (duration) | unmatched | 1786 [1415–2003] 26 | 1795 [1528–2197] 12 | 1848 [1726–1956] 5 |
| Collection | cam_return_start_after_result (duration) | all | 1786 [1166–2190] 50 | 1828 [1528–2197] 24 | 1828 [1569–1956] 6 |
| Collection | cam_return_start_after_result (duration) | cards4 | 1788 [1356–2190] 19 | 1843 [1724–2197] 11 | 1808 [1569–1848] 3 |
| Collection | cam_return_start_after_result (duration) | cards5 | 1743 [1166–1923] 13 | 1812 [1528–1999] 6 | — |
| Collection | cam_return_start_after_result (duration) | cards6 | 1802 [1415–2003] 15 | 1886 [1610–2014] 6 | — |
| Collection | cam_return_start_after_result (duration) | matched | 1815 [1166–1934] 18 | 1885 [1809–2014] 6 | — |
| Collection | cam_return_start_after_result (duration) | unmatched | 1785 [1415–2190] 29 | 1811 [1528–2197] 17 | 1848 [1726–1956] 5 |
| Collection | gather_after_result (duration) | all | 2057 [1560–2578] 50 | — | 2128 [1847–2244] 6 |
| Collection | banner_hold (duration) | all | 2424 [1933–3131] 50 | 2464 [1953–2837] 24 | 2540 [2157–3126] 6 |
| Collection | banner_hold (duration) | cards4 | 2471 [2024–3131] 19 | 2551 [2277–2837] 11 | 2320 [2157–2761] 3 |
| Collection | banner_hold (duration) | cards5 | 2412 [1933–2704] 13 | 2386 [1953–2605] 6 | — |
| Collection | banner_hold (duration) | cards6 | 2437 [2081–2811] 15 | 2398 [2027–2644] 6 | — |
| Collection | banner_hold (duration) | matched | 2518 [1933–2771] 18 | 2463 [2298–2644] 6 | — |
| Collection | banner_hold (duration) | unmatched | 2412 [2081–3131] 29 | 2473 [1953–2837] 17 | 2761 [2312–3126] 5 |
| Camera to table | cam_return_duration (duration) | all | 1596 [1444–1738] 50 | 1589 [1445–1811] 24 | 1572 [1496–1785] 6 |
| Bets open | rebet_label_after_result (duration) | all | 3374 [2734–3779] 50 | 3416 [3102–3786] 24 | 3374 [3222–3565] 6 |
| Bets open | hud_in_after_result (duration) | all | 3885 [3254–4465] 50 | 3615 [3288–4362] 24 | 3872 [3712–4365] 6 |
| Bets open | bets_open_after_result (duration) | all | 4392 [3785–4845] 50 | 3775 [3437–4362] 24 | 4310 [4168–4470] 6 |
| Bets open | bets_open_after_result (duration) | cards4 | 4381 [3828–4845] 19 | 3837 [3719–4362] 11 | 4254 [4168–4365] 3 |
| Bets open | bets_open_after_result (duration) | cards5 | 4395 [3785–4785] 13 | 3730 [3437–4179] 6 | — |
| Bets open | bets_open_after_result (duration) | cards6 | 4447 [3823–4703] 15 | 3765 [3539–4111] 6 | — |
| Bets open | bets_open_after_result (duration) | matched | 4402 [3785–4845] 18 | 3800 [3650–4362] 6 | — |
| Bets open | bets_open_after_result (duration) | unmatched | 4398 [3823–4785] 29 | 3762 [3437–4221] 17 | 4254 [4168–4470] 5 |
| Bets open | hud_in_duration (duration) | all | 486 [138–924] 50 | 148 [0–479] 24 | 418 [0–498] 6 |
| Bets open | cycle (commit) | all | 12525 [10633–15736] 50 | 12254 [9849–15122] 24 | 12342 [9652–13900] 6 |
| Bets open | cycle (commit) | cards4 | 11295 [10633–13370] 19 | 11211 [9849–12743] 11 | 11451 [9652–13900] 3 |
| Bets open | cycle (commit) | cards5 | 12504 [10805–14479] 13 | 12896 [11190–13841] 6 | — |
| Bets open | cycle (commit) | cards6 | 13727 [11952–15736] 15 | 13139 [12208–15122] 6 | — |
| Bets open | cycle (commit) | lightning2 | 11018 [10655–12504] 8 | 11190 [9849–12314] 5 | — |
| Bets open | cycle (commit) | lightning3 | 12960 [10747–14412] 17 | 11667 [10205–12299] 5 | — |
| Bets open | cycle (commit) | lightning4 | 12847 [10788–15736] 18 | 12030 [10345–13805] 8 | 13352 [12833–13900] 3 |
| Bets open | cycle (commit) | lightning5 | 13565 [12546–14479] 5 | 13841 [12590–15122] 5 | — |
| Bets open | cycle (commit) | matched | 13118 [11720–15736] 18 | 13504 [12314–15122] 6 | — |
| Bets open | cycle (commit) | unmatched | 11952 [10633–14008] 29 | 11667 [9849–13841] 17 | 11850 [9652–13352] 5 |
| Bets open | sound_after_bets_open (bets_open) | all | 1295 [1041–1643] 12 | — | — |
| Collection | sound_after_credit (credit) | all | 1076 [209–1282] 6 | — | — |
| Commit | sound_after_commit (commit) | all | -145 [-354–630] 3 | — | — |
| Deal | sound_after_land (land) | all | 102 [-108–381] 11 | — | — |
| Lightning cards | sound_after_lightning_last_settled (lightning_last_settled) | all | 298 [75–374] 3 | — | — |
| Lightning strike | sound_after_strike (strike) | all | 670 [265–1114] 3 | — | — |
| Result | sound_after_result (result_banner) | all | 1002 [100–1485] 5 | — | — |
| Reveal | sound_after_reveal (reveal) | all | 190 [-106–818] 15 | — | — |
| Camera to table | cam_win_start_after_result (duration) | all | — | -1074 [-2644–-66] 24 | — |

Reading the table: the wide min–max ranges are mostly the machine load (see Identity); p10–p90 in
`distributions.json` is the tighter core. Camera flights are the most stable beats (desktop dealing
flight 2.09 s [2.03–2.37], configured 2 s; return 1.60 s [1.44–1.74], configured 1.5 s).

## Reproduce

```bash
# browsers (headless GPU, private null sink): ~/.cache/edge-tmp/lb-rea/start-chrome.sh PORT PROFILE W H [DPR] [mobile]
tools/campaign.sh 9563 desktop desktop 2 18 desktop
MUTE_MUSIC=1 AUDIO_SINK=lb_rea_sink tools/campaign.sh 9563 desktop desktop 1 14 desktop-nomusic
AUDIO_SINK=lb_rea_sink tools/portrait.sh 9564 1 14 portrait
tools/surfaces.sh 9563 research/evidence/games-lightning-baccarat-rea/raw/surfaces-desktop
# analysis (Python with tools/requirements.txt; paths relative to the repository root)
python3 tools/analyse.py research/evidence/games-lightning-baccarat-rea/raw/<session> > analysis/<session>.jsonl
python3 tools/audio.py <session dir> analysis/<session>.jsonl > analysis/audio-<session>.jsonl
python3 tools/freeze.py ../cadence-bands.json distributions.json desktop=…,… portrait=…,… small=… --audio desktop=…
python3 tools/check_cadence.py ../cadence-bands.json     # standard library only
# LB-CX (2026-10-22): refreeze from rounds.jsonl with hand admission, Sound rows carried (stdlib only)
cp ../cadence-bands.json /path/old-bands.json; cp distributions.json /path/old-dist.json
python3 -I tools/freeze.py ../cadence-bands.json distributions.json --rounds rounds.jsonl \
  --keep-audio-from /path/old-bands.json,/path/old-dist.json --rejected rejected-rounds.jsonl
python3 -I tools/check_cadence.py ../cadence-bands.json --rounds rounds.jsonl
python3 -I -m unittest discover -s tools -p 'test_*.py'
# LB-CX3: the Rust authority for the third-card rule (from the repository root)
cargo test --test lightning_baccarat_rea_admission   # LB_REA_WRITE_SHAPES=1 rewrites tools/third-card-shapes.json
```
