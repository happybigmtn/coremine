# CM-36: American Roulette motion, timing and sound baseline

2026-10-20. An independent REA campaign against the live public demo of the reference (First Person
American Roulette, demo table `rng-rt-american0`, app `rng-roulette.horizon.preview`). Every number
here comes from this campaign's own captures; the 2026-10-20 research note in `~/.cache/edge-design/`
and the repo's terminal notes are used only as cross-checks, and every disagreement is listed in
[Corrections](#corrections-to-earlier-notes-and-the-spec). The still picture (camera poses and FOV,
lights, materials, layout metrics, result-tile geometry) is CM-40, not this document.

Status, kept separate as REA.md requires: **captured** (rounds, audio, surfaces below) and
**specified** (the frozen cadence table, [`cadence.json`](cadence.json)). Nothing here is
implemented, qualified or visually accepted; those belong to CM-46, CM-47, CM-48, CM-22 and CM-24.

Files in this directory:

| File | What it is |
| --- | --- |
| [`cadence.json`](cadence.json) | The frozen cadence tables: every beat's observed range per Playback-Rate profile and device, the anchor it is measured from, its tolerance and the configured value where the shipped bundle states one |
| [`distributions.json`](distributions.json) | Full distributions (n, min, p10, median, p90, max, mean, sd) for every beat, split by outcome, plus wheel motion and audio cues |
| [`rounds.jsonl`](rounds.jsonl) | One record per round (188 rounds): DOM beats, camera moves, wheel, chip and audio measurements |
| [`evidence-index.json`](evidence-index.json) | Sanitized index of every retained capture file (path, bytes, SHA-256) and every session (device, speed, rounds, frame-time quality) |
| [`evidence-index-20261020-cache.json`](evidence-index-20261020-cache.json) | Hash manifest of the earlier 2026-10-20 capture, copied beside this one for cross-checks |
| [`av-calibration.json`](av-calibration.json), [`av-calibration-headless.json`](av-calibration-headless.json) | Audio/video latency calibration of the headful and headless capture chains |
| [`rea/`](rea) | REA `compare_web_screenshots` Evidence for the matched-frame consistency checks |
| [`tools/`](tools) | The capture drivers and analysis scripts, exactly as run |

The captures themselves are private and gitignored, under
`research/evidence/american-roulette/cm36-20261020/` (4.2 GB: screencasts, headful video with audio,
null-sink audio, DOM observer logs, stills, captured bundles) and
`research/evidence/american-roulette/rea-20261020-cache/` (the earlier capture, 1.1 GB, copied with
its hashes). Paths below are relative to `cm36-20261020/` unless they say otherwise.

## Identity

| Item | Value | Source |
| --- | --- | --- |
| Reference build | game bundle `rngroulett.horizon.preview.0531f6f3.js` SHA-256 `4adb976b0ed42bb87d01093915d86ddf6245a9b4d9e35eb90330562d74de6591`; `commons.rng.af829020.js` `ba02d90c07d0a5376a6b8b0cfeacf61fe0e801cb42815953ed5d204155ba63df`; sound config `ecasOptions.json` `674bea0bfffe88d5323073c679a6a700ef7b81163e6cdbf2cbfbe418b9fe7e9e` | `raw/launch-desktop/launch-desktop.json` (network record of the launch) and `raw/bundle-app/` |
| Same build as the 2026-10-20 capture | yes: all three hashes equal the files in `rea-20261020-cache/bundle/` | `sha256sum` of both copies |
| REA | `rea-agents` **6.5.0**, CLI `scripts/rea.mjs` SHA-256 `526105418604cc6e5a202a6275b700814e27450bfaffd45e7510530ba669de8d` (equal to the `tools/rea-toolchain.json` pin), catalog 153 CLI / 207 MCP / 6 prompts, tools digest `805433f17bb4f709558ff20c04f96fe561fca2938fd0f459b1f8cc0f6b438ded`, combined catalog digest `405725e736ec8dc8483435b970acbf20f9f26b9f1fd25203b992f5ab4cd2a4f4`, bundled skill 42, MCP alignment `aligned` | MCP `binary_session` server identity in this session |
| REA not upgraded | npm `latest` is 6.7.0 (6.6.0 was tagged but never published). Its notes add no browser action, coordinate, drag or video capability that this campaign needs, and five MCP servers on this machine run 6.5.0, so the pinned 6.5.0 was kept | `gh release view rea-agents-6.7.0 -R morluto/rea` |
| Browser | Chromium 152.0.7977.82 (Arch), ANGLE Vulkan on the NVIDIA RTX 3080; headless (`--headless=new`) for the timed screencasts, headful on Xvfb (X11, never the desktop's Wayland session) for the audio-sink capture | `tools/gpu.mjs`, `chromium --version` |
| Analysis | Python 3.13, numpy 2.5.4, opencv-python-headless 5.0.0, scipy 1.18.1, FFmpeg n9.0.1 (NVENC) | [`tools/requirements.txt`](tools/requirements.txt) |

REA Evidence IDs from this session: static analysis of the captured game bundle
`ev_424df177d992ddf207bef841f7c366f672e67eab4131d695284b5504689bdf01` (370 modules, 231,697 AST
nodes, no parse failures; source selection: the game bundle only); feature trace of the timing-table
module 14755 (15 importing modules)
`ev_fc7937313ad04ce0bdd8007ff39d69199ed0afedbdd018a4fc7daae95fc7c62e`; screenshot comparisons in
[`rea/`](rea).

## Method

**Entry.** Each session starts with a fresh public launch (`tools/launch.mjs`): the product page,
the consent and age gates, then "Launch game". The headless browser opens the demo in a new tab
(`/mobile-game/`, with a 45 px "CLOSE GAME" wrapper bar), as in the 2026-10-20 capture. The headful
kiosk window instead loads the demo inline in an 862×485 frame, so the headful sessions open that
frame's own entry URL top-level, as a casino lobby launch does (no wrapper bar). The entry URL
carries a demo balance token and is kept only in `*.private.txt` files, which the index lists by
count, never by content or hash.

**Demo sessions expire.** A demo session ended with "SESSION EXPIRED" about 13 minutes after launch
in the first desktop attempt (kept in `raw/aborted/desktop-normal-session-expired/`), so every capture
was cut into chunks of 6–12 rounds, each after a fresh launch (`tools/campaign.sh`).

**Inputs.** A companion CDP driver (`tools/rounds.mjs`) sends mouse or touch input at canvas
coordinates measured from this campaign's own betting-view stills, logs every input with its epoch
time and coordinates, and reads the game's own `data-role` DOM to find DOM controls. The book is
0.10 on Red plus 0.10 straight up on 17 (one outside and one inside bet, so wins and losses both
occur); later rounds use REBET then SPIN. Speed is selected through the reference's own control
(desktop: the bottom-right speed menu; phones: Menu › Settings › Game speed) and confirmed from the
DOM before the first round. **The reference's default speed on a fresh profile is Fast.**

**Observer.** `tools/observer.js` is injected into the game's frame and is read-only. Every animation
frame it records the frame time, and on change only the wallet texts, the newest result, the result
banner text, the visible `data-role` set (every sixth frame) and the effective opacity and top edge
of the result tile, the rebet pills and the HUD controls. It sets no state and patches nothing. The
game wraps `requestAnimationFrame` itself; the observer uses that wrapped function.

**Recorders.**
- Timed rounds: CDP `Page.startScreencast` JPEG frames piped into h264 (NVENC) with each frame's
  compositor timestamp in `frames.json` (1440×900 desktop, 780×1688 portrait, 1688×780 landscape,
  1024×768 small). The game's own frame times stayed at a 16.7–18.0 ms median in every headless session;
  screencast delivery was 43–59 fps on average because other agents loaded the workstation (load
  15–31 on 20 cores); per-session frame-time percentiles are in `evidence-index.json`.
- Audio: each browser instance played into its own PipeWire null sink, recorded with FFmpeg from the
  sink monitor with wall-clock packet stamps. The headful sessions record the X screen (x11grab) and
  the sink into one file. Headless Chromium also emits audio, so the phone and 1024×768 sessions
  carry audio too.
- Calibration (`tools/calib.mjs`, `tools/av_calib.py`, [`av-calibration.json`](av-calibration.json)):
  five white flashes with 1 kHz beeps scheduled on Chromium's own output timestamp. The x11grab frame
  lags the page's rAF stamp by 42.6 ms (sd 0.6); recorded audio lags Chromium's scheduled output by
  +9 ms (sd 5), and Chromium reported an output latency of 24–32 ms; the headless chain records audio
  +0.3 ms (sd 6) after Chromium's scheduled output. A sound started on the frame of a DOM change is
  therefore recorded about 30–40 ms after the DOM stamp. Audio times below are raw recorded times.

**Music.** The reference plays a background playlist by default, which masks effects onsets. The
`headful-nomusic-*` (desktop) and `portrait-nomusic-*` (phone) sessions mute only the Music bus in
the reference's own Settings (All sounds and Game effects untouched, `settings-music.png` in each
session). Audio cue timings in the cadence table come from those sessions; the music-on sessions are
kept as the default mix.

**Analysis** (`tools/run-all.sh` recomputes everything from the raw captures):
- `analyse.py`: DOM beats per round, plus camera moves from a motion-energy curve (mean absolute
  frame difference over a region that only shows static scenery in every camera pose), widened to
  where the energy falls under 3% of the move's own peak.
- `wheel.py` + `wheel_events.py` (phone portrait): the wheel's projected ellipse is fitted from the
  green 0/00 pockets and their labels over the round; the rotor angle is the doubled-angle mean of the
  green blobs; the ball is the small round saturated-white blob that is not static. The ball-track
  ellipse is fitted from the ball's own on-track positions pooled over every round of the same camera
  pose. Angles are unwrapped through occlusions with the preceding 300 ms angular velocity.
- `chips.py` (desktop): brightness of the chip on 17 and the chip on Red in the 3/4 overview.
- `audio.py`: spectral-flux onsets and sustained 2–8 kHz segments per round.
- `aggregate.py` and `freeze.py`: distributions and the frozen table.

### REA capability use

As REA.md asks, per question: the capability, its input, whether it ran, and what it gave.

| Question | Capability (REA 6.5.0) | Input | Result | Usable finding | Limitation / reason |
| --- | --- | --- | --- | --- | --- |
| Which REA is this? | `binary_session` (MCP) | — | executed | version, CLI and catalog digests, alignment `aligned` | — |
| Where are the timing tables? | `analyze_javascript_application`, `detail: summary` | `raw/bundle-app/` with the game bundle selected (commons and sound config inventoried, not analysed) | executed, `ev_424df177…` | 370 modules, no parse failures | semantic graph partial (60,000-node ceiling); object-literal keys are not graph strings |
| Who reads the timing module? | `trace_application_feature`, module seed `14755`, incoming | `ev_424df177…` | executed, `ev_fc793731…` | 15 importing modules (camera controllers, round flow) | a string seed `minInitialSpinDuration` matched nothing (keys are not literals in the graph); the values themselves were read from the module text |
| Is the pose stable across sessions and speeds? | `compare_web_screenshots` (CLI) | four matched PNG pairs | executed | [`rea/`](rea) | pixel metrics only |
| Drive canvas input and record motion | `capture_browser_scenario` | — | available, not used | — | no coordinate, drag, hover or video action in 6.5.0; a companion CDP driver with an attributable input log was used, as REA.md prescribes |
| Read the game frame's DOM | `inspect_web_page`, `observe_web_session` | — | available, not used | — | the 2026-10-20 run recorded `attach_limited` at the cross-origin game frame; the read-only companion observer reads it instead |
| Read recorded traffic | `inspect_web_network_capture` | — | not used | — | no HAR/SAZ/mitmproxy recording exists; the CDP network log is not relabelled as HAR |
| Export loaded scripts | `export_web_scripts` | — | not used | — | needs a REA scenario's Evidence; bundle bytes were taken from the companion network record, hashed, and equal the 2026-10-20 copies |
| Reconstruction closure | `build_reconstruction_obligation_ledger`, `verify_reconstruction` | — | not used | — | nothing is implemented yet; CM-24 owns acceptance |

### Sessions

| Session | Device | Speed | Rounds | Notes |
| --- | --- | --- | --- | --- |
| `desktop-normal-c1`, `-c2` | 1440×900, headless | Normal | 11 + 11 | screencast 60 fps nominal |
| `desktop-fast-c1`, `-c2` | 1440×900, headless | Fast | 12 + 12 | |
| `portrait-normalx-c1`, `-c2` | 390×844 DPR 3, touch, Android Chrome UA | Normal | 11 + 11 | audio (music on) |
| `portrait-nomusic-normal-c1` / `-fast-c1` | 390×844 DPR 3 | Normal / Fast | 11 / 11 | audio, Music bus muted |
| `portrait-fastA-c1`, `-c2`, `portrait-fast-c1` | 390×844 DPR 3 | Fast | 11 + 11 + 12 | `fastA` were requested as Normal, but the speed radio was not set; the DOM confirmed Fast, so they are counted as Fast |
| `landscape-normal-c1` / `-fast-c1` | 844×390 DPR 3 | Normal / Fast | 6 / 8 | audio (music on) |
| `small-normal-c1` / `-fast-c1` | 1024×768 | Normal / Fast | 6 / 8 | audio (music on) |
| `headful-normal` / `-fast` | 1440×900 headful, audio sink | Normal / Fast | 8 / 10 | default mix (music on) |
| `headful-nomusic-normal` / `-fast` | 1440×900 headful, audio sink | Normal / Fast | 8 / 10 | Music bus muted |
| `surfaces-desktop`, `surfaces-portrait` | 1440×900, 390×844 | — | — | statistics, favourites, help, drag, keys |

188 timed rounds in all (desktop 1440×900: 22 Normal, 24 Fast; phone portrait: 33 Normal, 45 Fast); none of the counted rounds failed. Aborted attempts are kept under
`raw/aborted/` with the reason in their names. Phone emulation is browser-level (`--user-agent`,
`--touch-events`, `--force-device-scale-factor=3`, `--screen-info`) because the reference runs in a
cross-origin frame that does not inherit page-level CDP emulation; with an iPhone user agent the
canvas stayed black on this desktop GPU, so an Android Chrome user agent was used.

## The frozen cadence tables

[`cadence.json`](cadence.json) is the table CM-46, CM-47 and CM-24 test against: a beat passes when
it falls inside [min − tolerance, max + tolerance] of its row (tolerance 50 ms for DOM beats, 100 ms
for video beats, 150 ms for audio and wheel beats). Anchors: **commit** is the SPIN input;
**result** is the result tile appearing in the DOM; **bets open** is the result tile removed.
Branches split wins and losses where the reference does.

<!-- generated from cadence.json -->
#### Reference Normal

Median [min–max] n, in ms from the anchor.

| Cue | Beat (anchor) | Desktop 1440×900 | Phone portrait 390×844 | Phone landscape 844×390 | Desktop 1024×768 |
|---|---|---|---|---|---|
| Camera to wheel | cam to wheel start (commit) | 169 [120–242] 22 | 167 [99–328] 33 | 139 [120–147] 6 | 186 [169–198] 6 |
| Camera to wheel | cam to wheel end (commit) | 1949 [1906–2023] 22 | 1683 [1610–1778] 33 | 1645 [1634–1652] 6 | 1954 [1917–1976] 6 |
| Camera to wheel | cam to wheel duration (duration) | 1778 [1749–1798] 22 | 1511 [1415–1591] 33 | 1508 [1498–1514] 6 | 1765 [1744–1783] 6 |
| Launch | ball roll sound start (commit) | 432 [385–655] 8 | 410 [364–475] 11 | — | — |
| Launch | ui click sound (commit) | 183 [130–275] 8 | 140 [135–160] 11 | — | — |
| Pre-roll | first impact sound (commit) | 12594 [6691–14435] 8 | 12951 [11695–14065] 11 | — | — |
| Pre-roll | ball first seen on track (commit) | — | 1773 [1661–1994] 33 | — | — |
| Pre-roll | ball leaves track (commit) | — | 12397 [10831–13466] 33 | — | — |
| Landing | last impact sound to result (duration) | 420 [237–568] 8 | 271 [179–613] 11 | — | — |
| Landing | ball settled in pocket (commit) | — | 12823 [11774–14009] 29 | — | — |
| Landing | ball settled to result (duration) | — | 1901 [1028–2616] 29 | — | — |
| Result | result (commit) | 15202 [12788–16133] 22 | 15173 [12880–16014] 33 | 16164 [13400–16496] 6 | 14416 [13406–16271] 6 |
| Result | tile in start (result) | 49 [33–81] 22 | 49 [36–130] 33 | 44 [39–59] 6 | 75 [67–168] 6 |
| Result | tile in duration (duration) | 384 [365–392] 22 | 383 [288–404] 33 | 383 [364–400] 6 | 393 [281–432] 6 |
| Result | zoom at result start (result) | — | 8 [-35–22] 30 | — | — |
| Result | zoom at result duration (duration) | — | 439 [414–810] 30 | — | — |
| Credit | credit (result) | -31 [-48–-22] 9 | 0 [0–0] 20 | 0 [0–0] 4 | -52 [-71–-40] 4 |
| Credit | win amount in (result) | 0 [0–0] 9 | 0 [0–0] 20 | 0 [0–0] 4 | 0 [0–0] 4 |
| Collection | losing chip fade start (result) | 13 [7–35] 21 | — | — | — |
| Collection | losing chip fade end (result) | 741 [708–773] 21 | — | — | — |
| Collection | winning chips removed (result) | 4516 [4482–4549] 8 | — | — | — |
| Collection | win chip sound (result) | 4380 [4302–4415] 3 | 5959 [5949–5985] 7 | — | — |
| Rebet window | rebet pills in start (result) | 16 [10–27] 22 | 16 [7–39] 33 | 14 [9–18] 6 | 28 [13–40] 6 |
| Rebet window | rebet pills in duration (duration) | 374 [349–387] 22 | 379 [316–414] 33 | 383 [375–391] 6 | 372 [325–405] 6 |
| Rebet window | rebet pills hold (duration) | 3633 [3586–3650] 22 | 3634 [3594–3684] 33 | 3629 [3616–3634] 6 | 3617 [3558–3630] 6 |
| Rebet window | rebet pills out start (result) | 4023 [3982–4043] 22 | 4025 [3976–4070] 33 | 4022 [4015–4030] 6 | 4008 [3981–4022] 6 |
| Rebet window | rebet pills out end (result) | 4407 [4368–4452] 22 | 4413 [4364–4474] 33 | 4406 [4401–4412] 6 | 4398 [4351–4430] 6 |
| Camera to grid | leave wheel start win (result) | 8001 [7983–8023] 9 | 4002 [3960–4038] 20 | 4018 [4014–4030] 4 | 7985 [7966–8036] 4 |
| Camera to grid | leave wheel duration win (duration) | 530 [511–551] 9 | 1533 [1508–1632] 20 | 1516 [1503–1520] 4 | 512 [505–528] 4 |
| Camera to grid | leave wheel start loss (result) | 4007 [3985–4024] 13 | 4008 [3997–4050] 13 | 4027 [4024–4030] 2 | 4001 [3992–4010] 2 |
| Camera to grid | leave wheel duration loss (duration) | 515 [494–534] 13 | 827 [816–921] 13 | 800 [797–802] 2 | 507 [501–513] 2 |
| Camera to grid | final return start win (result) | — | 9581 [9559–9844] 20 | 9569 [9562–9579] 4 | — |
| Camera to grid | final return duration win (duration) | — | 800 [575–894] 20 | 799 [785–816] 4 | — |
| Bets open | tile out start win (result) | 8090 [8051–8127] 9 | 9660 [9617–9741] 20 | 9636 [9623–9639] 4 | 8096 [8066–8180] 4 |
| Bets open | tile out start loss (result) | 5443 [5415–5528] 13 | 6560 [6526–6638] 13 | 6542 [6539–6546] 2 | 5448 [5439–5457] 2 |
| Bets open | tile out duration (duration) | 233 [217–248] 22 | 232 [159–296] 33 | 235 [234–252] 6 | 219 [210–227] 6 |
| Bets open | bets open win (result) | 8352 [8299–8443] 9 | 9922 [9868–10063] 20 | 9905 [9872–9923] 4 | 8351 [8328–8422] 4 |
| Bets open | bets open loss (result) | 5695 [5663–5771] 13 | 6781 [6742–6869] 13 | 6776 [6773–6779] 2 | 5675 [5649–5700] 2 |
| Bets open | cycle win (commit) | 22996 [21523–24298] 9 | 25068 [22934–25804] 20 | 26077 [23306–26339] 4 | 22768 [21733–23734] 4 |
| Bets open | cycle loss (commit) | 21092 [18537–21830] 13 | 21926 [19660–22757] 13 | 22525 [21781–23269] 2 | 20552 [19133–21972] 2 |
| Bets open | rebet button sound after bets open (bets_open) | 1993 [1944–2130] 7 | 1975 [1946–2029] 9 | — | — |

#### Reference Fast

Median [min–max] n, in ms from the anchor.

| Cue | Beat (anchor) | Desktop 1440×900 | Phone portrait 390×844 | Phone landscape 844×390 | Desktop 1024×768 |
|---|---|---|---|---|---|
| Camera to wheel | cam to wheel start (commit) | 192 [137–250] 24 | 140 [98–310] 45 | 122 [114–154] 8 | 178 [125–255] 8 |
| Camera to wheel | cam to wheel end (commit) | 1964 [1922–2022] 24 | 1134 [1096–1314] 45 | 1124 [1107–1161] 8 | 1953 [1909–2034] 8 |
| Camera to wheel | cam to wheel duration (duration) | 1776 [1740–1798] 24 | 995 [956–1083] 45 | 997 [993–1007] 8 | 1777 [1768–1808] 8 |
| Launch | ball roll sound start (commit) | 362 [316–425] 10 | 395 [340–440] 11 | — | — |
| Launch | ui click sound (commit) | 131 [120–155] 10 | 135 [111–151] 11 | — | — |
| Pre-roll | ball first seen on track (commit) | — | 1200 [1147–1411] 45 | — | — |
| Pre-roll | ball leaves track (commit) | — | 5420 [4231–6174] 45 | — | — |
| Landing | last impact sound to result (duration) | 213 [-280–657] 10 | -147 [-251–394] 11 | — | — |
| Landing | ball settled in pocket (commit) | — | 6077 [5050–6857] 38 | — | — |
| Landing | ball settled to result (duration) | — | 1716 [1126–2600] 38 | — | — |
| Result | result (commit) | 8519 [6598–9681] 24 | 8001 [6247–9211] 45 | 7859 [6375–8779] 8 | 8759 [6343–8801] 8 |
| Result | tile in start (result) | 57 [35–91] 24 | 45 [35–91] 45 | 44 [38–136] 8 | 68 [52–90] 8 |
| Result | tile in duration (duration) | 384 [353–431] 24 | 383 [370–402] 45 | 382 [307–383] 8 | 375 [370–393] 8 |
| Result | zoom at result start (result) | — | 6 [-18–50] 36 | — | — |
| Result | zoom at result duration (duration) | — | 432 [386–680] 36 | — | — |
| Credit | credit (result) | -34 [-69–-18] 11 | 0 [0–0] 25 | 0 [0–0] 1 | -40 [-41–-38] 3 |
| Credit | win amount in (result) | 0 [0–0] 11 | 0 [0–0] 25 | 0 [0–0] 1 | 0 [0–0] 3 |
| Collection | losing chip fade start (result) | 15 [7–45] 24 | — | — | — |
| Collection | losing chip fade end (result) | 752 [727–824] 24 | — | — | — |
| Collection | winning chips removed (result) | 3330 [3268–3385] 11 | — | — | — |
| Collection | win chip sound (result) | 3183 [3153–3190] 5 | 4434 [3027–4441] 5 | — | — |
| Rebet window | rebet pills in start (result) | 21 [11–58] 24 | 14 [8–65] 45 | 13 [9–32] 8 | 22 [15–67] 8 |
| Rebet window | rebet pills in duration (duration) | 367 [331–387] 24 | 375 [329–395] 45 | 381 [376–391] 8 | 353 [300–383] 8 |
| Rebet window | rebet pills hold (duration) | 2643 [2596–2734] 24 | 2634 [2595–2782] 45 | 2632 [2608–2633] 8 | 2651 [2616–2669] 8 |
| Rebet window | rebet pills out start (result) | 3031 [2962–3111] 24 | 3027 [2984–3183] 45 | 3023 [3008–3031] 8 | 3025 [2993–3058] 8 |
| Rebet window | rebet pills out end (result) | 3417 [3346–3474] 24 | 3411 [3364–3543] 45 | 3407 [3389–3420] 8 | 3412 [3391–3437] 8 |
| Camera to grid | leave wheel start win (result) | 3748 [3658–3786] 11 | 3006 [2962–3180] 25 | 3016 [3016–3016] 1 | 3753 [3724–3769] 3 |
| Camera to grid | leave wheel duration win (duration) | 533 [509–564] 11 | 1016 [860–1114] 25 | 980 [980–980] 1 | 531 [500–546] 3 |
| Camera to grid | leave wheel start loss (result) | 3016 [2978–3059] 13 | 3010 [2960–3031] 20 | 3020 [3000–3025] 7 | 2997 [2989–3021] 5 |
| Camera to grid | leave wheel duration loss (duration) | 518 [492–592] 13 | 818 [813–914] 20 | 799 [797–817] 7 | 518 [478–555] 5 |
| Camera to grid | final return start win (result) | — | 4759 [4658–4820] 25 | 4763 [4763–4763] 1 | — |
| Camera to grid | final return duration win (duration) | — | 808 [759–882] 25 | 787 [787–787] 1 | — |
| Bets open | tile out start win (result) | 3844 [3776–3874] 11 | 4820 [4801–4888] 25 | 4806 [4806–4806] 1 | 3840 [3801–3878] 3 |
| Bets open | tile out start loss (result) | 4482 [4442–4540] 13 | 5547 [5514–5630] 20 | 5524 [5512–5563] 7 | 4494 [4422–4526] 5 |
| Bets open | tile out duration (duration) | 230 [191–280] 24 | 232 [177–244] 45 | 233 [217–245] 8 | 238 [204–309] 8 |
| Bets open | bets open win (result) | 4082 [4041–4146] 11 | 5077 [5056–5150] 25 | 5073 [5073–5073] 1 | 4141 [4068–4171] 3 |
| Bets open | bets open loss (result) | 4716 [4685–4893] 13 | 5777 [5748–5845] 20 | 5762 [5739–5796] 7 | 4749 [4672–4812] 5 |
| Bets open | cycle win (commit) | 12674 [11300–13827] 11 | 13508 [11348–14279] 25 | 13853 [13853–13853] 1 | 12866 [11476–12972] 3 |
| Bets open | cycle loss (commit) | 12583 [11367–14158] 13 | 13663 [12118–14989] 20 | 13471 [12131–14367] 7 | 13474 [11016–13589] 5 |
| Bets open | rebet button sound after bets open (bets_open) | 1976 [1941–1997] 9 | 1983 [1957–2073] 10 | — | — |

Audio rows come from the music-off sessions (desktop: the headful 1440×900 sessions, the same
layout; phone: `portrait-nomusic-*`); the Fast "first impact sound" is omitted because in Fast the
first strong onset falls on the track roll as often as on the descent. Ball rows come from the phone
portrait top-down wheel (the desktop 3/4 overview occludes and foreshortens the ball
track, so only the rotor is measured there). "Bets closed" has no row: the reference has no betting
countdown and SPIN is the commit, so betting closes at the commit itself.

### What the round looks like

**Desktop (1440×900 and 1024×768, identical timings).** The camera leaves the grid about 170 ms after
the commit and reaches the 3/4 overview 1.78 s later (cubic ease, configured 1.8 s). The ball is
launched about 0.4 s after the commit (the roll sound starts; the ball is already on the track when the
camera arrives). The result arrives 12.8–16.1 s (Normal) or 6.6–9.7 s (Fast) after the commit. In one
frame the balance is credited and the result number enters the strip (30–50 ms before the result tile),
then the tile fades in over 384 ms and the rebet pills over 370 ms. The losing chips fade where they
sit from the result, over about 0.73 s (configured "losing chips fade-out delay" 3 s / 2 s is not what a
player sees). A winning chip stays on the felt and is collected at result + 4.5 s (Normal) or + 3.3 s
(Fast), with a one-second chip sound that starts about 0.14 s earlier. The pills leave at result + 4.0
s (Normal) or + 3.0 s (Fast), fading for 380 ms. The camera returns to the grid in about 0.52 s:
on a loss at result + 4.0 s (Normal) or + 3.0 s (Fast); on a win at result + 8.0 s (Normal) or + 3.75 s
(Fast). Betting opens when the tile is removed: loss + 5.7 s / + 4.7 s, win + 8.35 s / + 4.08 s. About
2.0 s after betting opens, SPIN turns into the blue REBET with a short UI sound.

**Phone portrait.** The flat vertical board tilts up to a near top-down wheel in 1.51 s (Normal) or
0.99 s (Fast) (configured 1.5 s / 1.0 s, the phone camera table). At the result the camera zooms on
the wheel for 0.45 s (configured 0.5 s). At result + 4.0 s (Normal) or + 3.0 s (Fast) it leaves the
wheel: on a loss straight back to the flat board (0.84 s; configured 0.8 s); on a win to a 3D overview
of the wheel and table for the payout (1.53 s Normal, 1.02 s Fast; configured 1.5 s / 1.0 s), then back
to the flat board (0.80 s; configured 0.8 s) just before betting opens. Betting opens at loss + 6.8 s /
+ 5.8 s and win + 9.9 s / + 5.1 s.

**Phone landscape.** Not the desktop scene: betting happens on a flat horizontal board (the desktop
grid seen from above, chips and SPIN below it). On SPIN the camera moves over a near top-down wheel at
the left (1.51 s / 1.00 s), then follows the portrait pattern without the zoom at the result: loss
straight back to the board, win via the 3D payout overview.

## Wheel and ball motion

From the phone portrait top-down wheel ([`distributions.json`](distributions.json) `wheel`; desktop
rotor values agree):

| Quantity | Normal | Fast |
| --- | --- | --- |
| Rotor angular velocity | 63.1 °/s median [62.5–63.9], about 10.5 rpm (desktop 62.5 [61.6–63.6]) | 63.0 °/s [62.5–64.7] (desktop 61.7 [59.2–63.8]) |
| Rotor decay within a round | none measurable: first-to-last revolution change 0.0003 /s median, p10–p90 −0.0015 to 0.0020 /s | — (windows under two revolutions) |
| Rotor direction | clockwise on screen | clockwise |
| Ball direction | counter-clockwise, every round (33/33) | counter-clockwise (45/45) |
| Ball angular velocity at first sighting (≈1.75 s / 1.2 s) | 437 °/s median | 250 °/s median |
| Ball angular velocity just before leaving the track | 153 °/s [126–180] | 162 °/s [131–189] |
| Ball deceleration on the track (ω ∝ e^(−kt)) | k = 0.099 /s [0.080–0.142] | k = 0.109 /s [0.083–0.337] |
| Ball revolutions on the track, observed (first sighting to leaving) | 8.8 [7.0–10.5] | 2.5 [1.7–3.8] |
| Ball revolutions from launch (model-assisted: fit extrapolated to a 0.65 s launch) | 10.5 [8.4–12.3] | 3.0 [2.2–4.8] |
| Ball leaves the track (from commit) | 12.4 s [10.8–13.5] | 5.4 s [4.2–6.2] |
| Descent, leaving the track to reaching the pocket ring and moving with the rotor | 0.72 s [0.25–1.10] | 0.67 s [0.23–1.24] |
| Radial rebounds during the descent (the ball moving outward again) | 1 [0–2] | 1 [0–2] |
| In the pocket ring, moving with the rotor, to the result tile | 1.90 s [1.03–2.62] | 1.72 s [1.13–2.60] |

In the same phone music-off rounds the first strong impact sound comes 0.32 s [0.17–0.80] after the
ball visibly leaves the track (Normal), and audible fret contacts continue for about 1.8 s after the
ball reaches the pocket ring, the last one 0.27 s [0.18–0.61] before the tile (Normal); the visual
"moving with the rotor" mark is the pocket-ring entry, and the ball finally rests about 0.2–0.6 s
before the tile.

The audio confirms the shape on desktop: the ball-roll sound runs from about 0.4 s after the commit
until just after the result (it ends a median 0.14 s after the tile in Normal), with a burst of 5–12 strong
impacts in its last 2–3 s, the last one 0.24–0.57 s before the tile (Normal).

Configured spin parameters in the bundle: `minInitialSpinDuration` / `maxInitialSpinDuration` 7–8 s
(Normal) and 0.5–0.6 s (Fast) — the open-loop time before the server outcome is applied; the ball is
still on the track for about 4–5 s after it in both speeds.

## Camera moves: observed beside configured

Configured values are the shipped bundle's tables in webpack module 14755 of
`rngroulett.horizon.preview.0531f6f3.js` (desktop table chosen by `$U(speedMode)`, phone table by
`b9(speedMode, isXLR)`, both found by the REA trace above).

| Move | Device | Observed Normal | Configured Normal | Observed Fast | Configured Fast |
| --- | --- | --- | --- | --- | --- |
| Grid → wheel overview | desktop | 1.78 s [1.75–1.80] | 1.8 s | 1.78 s [1.74–1.80] | 1.8 s (`QuickSpin` variant 1.0 s, not seen) |
| Wheel → grid | desktop | 0.52 s [0.49–0.55] | 1.0 s | 0.52 s [0.49–0.59] | 0.5 s |
| Board → wheel | phone portrait | 1.51 s [1.42–1.59] | 1.5 s | 1.00 s [0.96–1.08] | 1.0 s |
| Zoom at result | phone portrait | 0.44 s [0.41–0.81] | 0.5 s | 0.43 s [0.39–0.68] | 0.5 s |
| Wheel → payout overview (win) | phone portrait | 1.53 s [1.51–1.63] | 1.5 s | 1.02 s [0.86–1.11] | 1.0 s |
| Wheel → board (loss) | phone portrait | 0.83 s [0.82–0.92] | 0.8 s | 0.82 s [0.81–0.91] | 0.8 s |
| Payout overview → board (win) | phone portrait | 0.80 s [0.58–0.89] | 0.8 s | 0.81 s [0.76–0.88] | 0.8 s |
| Board → wheel | phone landscape | 1.51 s [1.50–1.51] | 1.5 s | 1.00 s [0.99–1.01] | 1.0 s |

"Observed" is the visible motion (energy above 3% of its peak); an ease-in-out loses a few percent at
each end, so observed is slightly shorter than configured when they agree. The desktop return in
Normal is the one real disagreement: the player sees 0.52 s, not 1.0 s. Other configured values:
intro crane `introToBettingGridDuration` 5 s / 2.5 s (not re-measured here), idle tour after 20 s,
winning animation 4 s / 0.7 s, rebet dialogue 4 s / 3 s (observed: pills from in-start to out-start
4.01 s / 3.02 s).

## Sound against the visual cues

From the music-off headful sessions (desktop 1440×900; raw recorded times, about 40 ms after the
page event that triggers them):

| Sound | Normal | Fast | Visual cue it accompanies |
| --- | --- | --- | --- |
| UI click | commit + 183 ms [130–275] | + 131 ms [120–155] | the SPIN press (camera starts at + 170 ms) |
| Ball-roll start | commit + 432 ms [385–655] | + 362 ms [316–425] | the launch; 171 ms [79–262] after the camera starts |
| Strong impacts | 8 [5–12] in the last 2–3 s before the result | 13 [5–88] | the descent and pocket contacts |
| Last impact | 420 ms before the result [237–568 before] | 213 ms before the result [280 after – 657 before] | the ball settling |
| Ball-roll end | 140 ms after the result [23 before – 323 after] | 270 ms after the result [107 before – 484 after] | the result tile |
| Winning-chip sound (1.0 s) | result + 4.38 s [4.30–4.42] | + 3.18 s [3.15–3.19] | the winning chips collected (visual + 4.52 s / + 3.33 s) |
| REBET button sound | bets open + 1.99 s [1.94–2.13] | + 1.98 s [1.94–2.00] | SPIN becoming REBET |
| At the result itself | silence: no chime, no voice | silence | — |

On the phone (portrait, music-off sessions) the sounds are the same set, placed by the phone's own
camera sequence: UI click + 140 ms [135–160] (Normal) / + 135 ms [111–151] (Fast); roll start + 410 ms
[364–475] / + 395 ms [340–440]; last impact 0.27 s [0.18–0.61] before the tile (Normal); the
winning-chip sound at result + 5.96 s [5.95–5.98] (Normal), while the camera holds the 3D payout
overview, and about + 4.4 s (Fast); the REBET button sound 1.98 s after betting opens in both speeds.

The served game configuration has `disable_dealer_voiceover = true`, so no voice line ("No more bets",
the called number) plays in this demo, and none was heard. The sound package is `evo-roulette-rng`.
Loss rounds have no sound between the result and the REBET button sound. The music-on sessions
(headful, phones, 1024×768) give the same launch and impact pattern under the playlist.

## Surfaces exercised

All with stills in `raw/surfaces-desktop/` and `raw/surfaces-portrait/`:

- **Statistics** (desktop drawer; phones via Menu): tabs HOT/COLD (hot five, cold five, a wheel heat
  ring, a "LAST 50 ROUNDS" slider), ADVANCED (0/00, dozens, columns, 1–18, even, red, black, odd, 19–36
  as percentages) and LAST 500 (the recent numbers as a grid). The statistics are the table's results
  history, not the player's. Help says hovering a statistic highlights the matching bet spot and a
  click places it.
- **Favourites**: tabs FAVOURITE, SPECIAL, STRAIGHT UP. "SAVE LAST BET" (enabled after a played round)
  opens an inline name editor prefilled with a generated name ("2 CHIPS: 17, RED") and a confirm check;
  the saved row shows the name and amount ($0.20); clicking a row places the whole book in one action
  (TOTAL BET became $0.20). An edit mode shows a delete control per row. The demo account's list is
  shared by every demo player (it already held other players' entries), so the entry made here was
  deleted again and the list left as found. Help: up to 30 favourites, chronological, hover previews
  the placement, a placed favourite can be multiplied.
- **Help** ("How To Play"): one scrolling document with 16 chapters (Game Rules, Bet Types, Neighbour
  Bets, Favourite & Special Bets, Winning Numbers, Your Recent Results, Payouts, Return to Player,
  Place Bets, Live Support, Autoplay, Speed, Sound, Game History, Disconnection Policy, Shortcut Keys).
  RTP 94.74% for all bets except Five (92.11%). The text is kept privately in
  `raw/surfaces-desktop/help-text.txt` (proprietary, not committed).
- **Drag placement**: dragging a chip from the tray onto the felt places nothing (desktop mouse and
  phone touch). Dragging an already placed chip moves it to the cell under the release point (17 → 23
  on desktop, a 17/20 split → 20/23 on the phone), with the total unchanged. The served configuration
  has `chip_drag_allowed = true` and `chip_drag_allowed_mobile = true`; `enable_snapper_feature =
  false`. A tap on a cell boundary on the phone places a split.
- **Hover** on an outside bet highlights every covered number on the grid.
- **Keys** (desktop; Help's Shortcut Keys chapter, observed where marked): Space repeats the last bet
  (observed: $0.20 placed), a second Space starts the spin (observed); number keys select chips;
  Ctrl+Z, Delete or Backspace undo; Esc closes windows.
- **Hold to clear**: holding Undo clears every bet after 1.035 s of holding (observed with the DOM
  observer, `raw/surfaces-desktop/undo-hold.json`); Help says 3 seconds.
- **Immersive spin: not enabled.** No control in Settings or Menu, no Help chapter, and the served
  game configuration has no `show_immersive_spin` key, so the bundle's default `false` applies; the
  same holds for `show_quick_spin` (default `false`). `show_rebet_spin = true`,
  `feature-speed-modes = true`, `feature-quick-camera-movement = true`, `payout_camera_position =
  fixed`, `autoplay_api = true`. A root element carries `data-role="current-view-immersivev2"`, which
  reads as the HUD skin's name; nothing immersive was shown.
- **Settings** (desktop): All sounds, Game effects and Music volume with mute toggles (Music defaults
  to about 40%). On phones Settings also holds Game speed (Fast | Normal radio).

## Matched-frame checks (REA `compare_web_screenshots`, channel threshold 16)

| Pair | Changed pixels | Reading |
| --- | --- | --- |
| Desktop betting view, Normal session vs Fast session | 1.66% | same camera pose; only the results strip and wallet differ |
| Desktop 3/4 overview at result + 600 ms, Normal vs Fast | 5.3% | same overview pose in both speeds (wheel angle and tile differ) |
| Portrait board, chunk 1 vs chunk 2 | 0.49% | stable layout |
| Portrait board, 2026-10-20 still `key/m01` vs this campaign | 17.8% | same layout; results strip, selected chip and wrapper state differ |

## Corrections to earlier notes and the spec

| Topic | Earlier note or spec | This campaign | Consequence |
| --- | --- | --- | --- |
| Desktop camera grid → wheel, Normal | "about 2.1 s" (note), spec "about 2.1 s" | 1.78 s visible, configured 1.8 s | cadence table |
| Desktop camera, Fast | "about 1.85 s desktop, 1.5 s portrait (configured 1.0 s)" | desktop 1.78 s (configured 1.8 s for desktop; the 1.0 s value is the phone table and the unused QuickSpin variant); portrait 0.99 s | cadence table |
| Camera back to grid | Normal "result + 7.5 s over 1.0 s"; Fast "result + 3.1 s over 0.8 s" | desktop 0.52 s in both speeds; Normal win + 8.0 s, loss + 4.0 s; Fast win + 3.75 s, loss + 3.0 s | the move depends on the outcome |
| Bets open | Normal "result + 8.3 s", Fast "result + 4.7 s" | Normal win + 8.35 s, loss + 5.70 s; Fast win + 4.08 s, loss + 4.72 s (desktop) | outcome-dependent |
| Losing chips | "fade from result + 3 s / + 2 s" (config `losingChipsFadeOutDelay`) | fade from the result over 0.73 s in both speeds | cadence table |
| Rotor | spec: "decays exponentially over the whole round" | constant within ±0.3%/s over a round (63 °/s) | an EDGE adaptation if kept; CM-46 |
| Ball | "1–3 deflector bounces" (plan) | 0–2 radial rebounds, median 1; 8.8 (Normal) and 2.5 (Fast) observed revolutions on the track | cadence `motion` |
| Launch | "about + 1.3 s" | roll sound + 0.43 s / + 0.36 s; the ball is on the track before the camera arrives | cadence table |
| Hold to clear | Help text 3 s; note ≈ 1.0 s | 1.035 s | unchanged (≈ 1.0 s) |
| Landscape phone | spec: "the desktop scene with the camera pulled in" (an adaptation until captured) | a flat horizontal board; on SPIN a top-down wheel at the left; win via a 3D payout overview | CM-22 |
| Phone win payout | not described | portrait and landscape show a 3D overview of wheel and table for the payout (1.5 s / 1.0 s in), then return to the flat board | CM-22 |
| Drag | spec: "drag placement on desktop not offered" (EDGE decision) | the reference moves placed chips by drag, desktop and touch; tray drags place nothing | the EDGE decision stands; noted |
| Default speed | "Normal explicitly selected" (repo notes) | Fast on a fresh profile | — |
| Voice | spec mentions the reference's voice lines | disabled in this demo (`disable_dealer_voiceover = true`) | — |
| Immersive spin | open | not enabled | — |

## Limitations and unknowns

- Ball parameters are image-plane measurements on the phone's near top-down view; perspective adds
  a periodic error that cancels over a revolution but not within one. Instantaneous angular velocity
  is reliable to about ±10%; revolutions to about ±0.3. On the desktop 3/4 overview the ball is not
  measured at all.
- The ball's launch is not seen: the camera is still moving. The launch time comes from the roll
  sound, and "revolutions from launch" is a model-assisted estimate, labelled as such.
- "Radial rebounds" counts outward ball motion of more than 0.025 track radii during the descent; it is
  a lower bound for deflector and fret contacts. The audio impact counts (5–12 in Normal) are higher.
- Screencast frames arrive at 43–59 fps under load, so video beats are quantised to the actual frame
  intervals (17–33 ms typical); every frame carries its own compositor time. The headful game ran at
  20–30 fps on Xvfb (software presentation), so headful sessions are used for audio only; their DOM
  timings agree with the headless ones (Normal result median 15.20 s against 15.20 s).
- The phone sessions emulate a phone in desktop Chromium (Android user agent, touch, DPR 3); a real
  device was not used.
- The losing-chip and winning-chip measurements are desktop-only (the phone wheel view hides the board).
- The intro crane and the idle attract tour were not re-measured (configured 5 s / 2.5 s and 20 s).
- Rounds per profile: 22–34 on desktop 1440×900 and phone portrait (the acceptance devices); 6–8 on
  phone landscape and 1024×768, enough for ranges, not for tails.
- The DOM observer runs in every timed round. It is not V8 coverage, but it reads layout every frame;
  on the probe instance the game's frame times were the same with and without it (33.3 ms median at
  idle on the headful instance, 16.7 ms on the headless ones).
- Programmatic steps that are not player input: the speed radio on a landscape phone and the Music
  control are scrolled into view (`scrollIntoView`) inside the Settings drawer before they are tapped.

## Reproduce

```bash
# capture (each chunk launches the public demo afresh); see tools/*.sh for the exact sequences
tools/campaign.sh 9362 desktop desktop normal 2 11 desktop-normal
MUTE_MUSIC=1 tools/headful.sh normal 8 headful-nomusic-normal
# derive everything from the raw captures
tools/run-all.sh
python3 tools/freeze.py analysis/distributions.json analysis/cadence.json
python3 tools/index.py . analysis/evidence-index.json
# check the committed table against the ticket's acceptance (standard library only)
python3 games/american-roulette/validation/cm36-rea-baseline/tools/check_cadence.py
```

The tools expect the private evidence layout and a Python environment with
[`tools/requirements.txt`](tools/requirements.txt); paths to that environment are the workstation's.
