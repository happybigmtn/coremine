# Golden Wealth Baccarat: REA baseline (2026-10-21)

Measurements of the reference (Evolution's First Person Golden Wealth Baccarat) for EDGE's browser table. The
write-up, with method, gaps and citations, is
[`research/games-local/golden-wealth-baccarat-rea.md`](../../../../research/games-local/golden-wealth-baccarat-rea.md).

| File | Use |
| --- | --- |
| `cadence-bands.json` | Timing fixture: a beat passes inside [min − tolerance, max + tolerance] of its device and branch row. One Playback Rate only (the reference offers none) |
| `distributions.json` | Full distributions behind the bands |
| `rounds.jsonl` | The 105 timed rounds, one per line |
| `hud-boxes.json` | HUD layout at 1440×900, 1024×768, 390×844, 844×390 |
| `scene.json` | Camera targets and moves, lights, scene graph |
| `sound-cues.json` | Sound-event map and observed cue timings |
| `evidence-index.json`, `reference-resources.json` | Hashes of the private captures and of every reference resource |
| `tools/` | Drivers and analysis, as run (`aggregate.py` regenerates the JSON from `research/evidence/games-golden-wealth-baccarat-rea/raw`, or with `--rounds rounds.jsonl` from the committed rounds; `faces.py` reconciles face detections with the card count; `check_cadence.py` checks the bands against the rounds; `tools/tests/` are their unit tests) |

Regenerate: `PYTHON=<venv with numpy, opencv-python-headless, scipy> python tools/aggregate.py ../../../../research/evidence/games-golden-wealth-baccarat-rea/raw .`
then `python3 tools/check_cadence.py`.

Without the private captures, re-freeze from the committed rounds: `python3 -I tools/aggregate.py --rounds rounds.jsonl .`
(and `python3 -I tools/index.py --resources-from reference-resources.json .` for the resource index). Tests:
`python3 -I -m unittest discover -s tools/tests`.

Face rows (`face_1`…`face_4`, `face_last_to_result`, `flip_sound_to_face`) freeze only rounds whose pixel face
detections reconcile with the server's card count and the reveal order (one per dealt card, increasing, the last
before the result; `tools/faces.py`). Every other round is listed with its reason under each device's
`face_detections.unresolved` in `cadence-bands.json` and keeps its raw detections in `rounds.jsonl` (GW-R1).
