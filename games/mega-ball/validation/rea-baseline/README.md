# Mega Ball REA baseline (games-mega-ball-rea)

2026-10-21. An REA deconstruction of Evolution's First Person Mega Ball public demo
(https://games.evolution.com/first-person/first-person-mega-ball/), made for EDGE's Mega Ball table in
the games workflow (playbook §2 step 1), following the American Roulette precedent (CM-40 and CM-36).
The findings, with citations, are in
[`research/games-local/mega-ball-rea.md`](../../../../research/games-local/mega-ball-rea.md). This
directory holds the machine-readable results and the tools exactly as run.

Status, kept separate as REA.md requires: **captured** (the first campaign, whose rounds stayed on its
capture workstation) and **specified** (the frozen bands in `cadence-bands.json`). Nothing here is
implemented, qualified or visually accepted.

**What is committed, and why it is configured.** The first campaign's timed rounds, distributions, audio
and layout dumps were not committed. On 2026-10-21 a fleet node retried the capture and the public demo
refused it: "Please note that free play demo mode is not available in your jurisdiction." (no game frame;
`raw/launch-desktop/probe-desktop.json`). The bands are therefore built from `bundle-facts.json`, and each
row says whether its value is configured, derived, reported (the first campaign's prose figure, found by
quote in the research document) or unmeasured.

| File | What it is |
| --- | --- |
| [`cadence-bands.json`](cadence-bands.json) | The frozen timing bands, schema 2: every beat of a round per Playback Rate (Fast, Normal, Relax), its anchor, tolerance, source, the configured value or derived lo–hi with its formula, reported figures with their quotes, one open gap, and the sound cues per rate with trigger and offset. `tools/check_cadence.py` checks it against `bundle-facts.json` and the research document |
| [`distributions.json`](distributions.json) | Empty: no round was timed. `tools/aggregate.py` writes the full distributions (n, min, p10, median, p90, max, mean, sd) from a captured campaign |
| [`rounds.jsonl`](rounds.jsonl) | One configured reference timeline per rate (`measured: false`, anchored at ball 1, one Mega Ball, concurrent camera moves). After a capture, `tools/aggregate.py` writes one record per timed round instead |
| [`bundle-facts.json`](bundle-facts.json) | Literal values from the shipped bundle and the served configuration: timing table, ball-draw delays, camera poses, Mega multiplier reel, sound cues, refusals. Each has an anchor string and offset; `tools/verify_bundle_facts.py` re-checks them against a private bundle copy (`MB_BUNDLE`) |
| [`layout.json`](layout.json) | The first campaign's reported boxes at 1440×900 and the configured layout facts; the other three viewports are unmeasured |
| [`evidence-index.json`](evidence-index.json) | Sanitized index of this node's private evidence (path, bytes, SHA-256 per file) and the demo probe |
| [`rea/`](rea) | REA pixel comparisons of betting stills from the first campaign |
| [`tools/`](tools) | Capture drivers (`*.mjs`, `*.sh`) and analysis (`*.py`) |

The private evidence is gitignored under `research/evidence/games-mega-ball-rea/` of the canonical checkout
on the node that captured it. Rebuild:

```
python3 tools/configured_bands.py && python3 tools/check_cadence.py     # the configured bands
python3 tools/index.py $EV evidence-index.json                          # EV = the evidence root
```

To capture where the demo is offered (paths from the environment; `GL=swiftshader`, `VIDEO_CODEC=libx264`
and `--no-sandbox` on a GPU-less node; `AUDIO_SINK` names a PulseAudio null sink for audio):

```
CHROMIUM=... tools/start-chromium.sh
tools/campaign.sh desktop desktop normal 1 8 desktop-normal     # likewise fast 5, slow 4
tools/run-camera.sh $EV/raw $EV/camera.jsonl; tools/run-audio.sh $EV/raw $EV/audio.jsonl   # numpy, opencv, ffmpeg
CAMERA_JSONL=$EV/camera.jsonl AUDIO_JSONL=$EV/audio.jsonl python3 tools/aggregate.py $EV/raw .
```

`tools/aggregate.py` still writes the first campaign's schema 1 (measured rows with `frame_rate_fit`).
Merge its `observed` distributions into the schema 2 rows before running `tools/check_cadence.py`, which
then checks every measured configured or derived beat's median against its band, widened by the row's
tolerance and one 60 fps frame (balls 2..16 pooled: twice the tolerance); a beat outside it fails unless
the row records the difference as an open `gap` (printed as GAP).

What a capture run guarantees (MB-26), and how it fails instead:

- **Viewport.** `rounds.mjs` applies its device's profile (`tools/capture-lib.mjs` `PROFILES`; `METRICS`
  overrides the size) in its own CDP session, since overrides end with the session that set them, then
  measures the page and stores `viewport` in `session.json`. A viewport other than the profile's stops the
  run (exit 4) before any round.
- **Rate.** The requested rate is read back (desktop speed icon, phone radio) and must show on every
  indicator, retried three times on desktop; otherwise the run stops (exit 5) with `speedConfirmed: false`.
  `analyse.py` marks each round `speed_confirmed` (older sessions: from their `speed-set` note) and
  `aggregate.py` excludes and names every unconfirmed session, so no other rate's timings enter a profile.
- **Video clock.** `screencast.mkv` is a constant 60 fps on a real-time timeline: each screencast frame is
  held until the next frame's compositor timestamp (the last for the median interval), so a low or
  uneven capture rate keeps pauses and durations; `frames.json` holds each source frame's times and
  `video.json` the mapping (frame i starts at video frame round((ts_i − ts_0) · 60 / 1000)).
- **Coverage.** `rounds.mjs` exits 2 when fewer rounds than requested completed (evidence kept);
  `campaign.sh` runs every chunk, keeps the code-3 retry (the phone Settings drawer), and exits 1 when
  any launch or round run failed; the `run-*.sh` wrappers print `…-FAILED` and exit 1 then.

Tests: `python3 -m unittest discover -s tools/tests` and `node --test tools/tests/` (the video test
needs ffmpeg and ffprobe).

Rules kept: every input came from the companion driver with an epoch-stamped log; the observer and the
dumps only read the DOM; no timer, RNG, response or game state was changed; nothing of the reference
(asset, texture, mesh, sound, font, logo or name) is copied into the product. Launch responses that
carried session or wrapper tokens were deleted after their game keys were copied; websocket bodies are
kept only in `*.private.*` files, which the index counts but never hashes.
