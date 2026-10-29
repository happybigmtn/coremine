# Baccarat REA baseline (2026-10-21)

Machine-readable results of the REA campaign against Evolution's First Person Baccarat public demo (table A,
Commission, build `rngbaccara.regular.35bde5e5.js`). The write-up, with method, every measurement, the
configured/observed split, "Reading the bands" and the unresolved gaps, is
[`research/games-local/baccarat-rea.md`](../../../../research/games-local/baccarat-rea.md).

| File | Contents |
| --- | --- |
| `cadence-bands.json` | Frozen timing bands, the test fixture (also at `../cadence-bands.json`, the sibling-game path) |
| `distributions.json` | Full distributions per row, with the 60 fps `frame_regression` estimate |
| `rounds.jsonl` | 110 per-round records |
| `configured.json` | Values the reference build states (rates, choreography, card motion, cameras, geometry, sound cue lengths) |
| `layout.json` | HUD boxes, fonts and colours at 1440×900 (table and room view), 390×844, 1024×768 |
| `evidence-index.json` | Sanitised index of the private captures (`research/evidence/games-baccarat-rea/`, gitignored) |
| `tools/` | Capture drivers and analysis scripts as run (commit `1d75e14d`); `observer.js`, `analyse.py` and `aggregate.py` revised 2026-10-22 with tests, `check_schedule.py` checks the spec's Normal schedule |

Bands are for order and holds; for absolute times prefer `configured.json` and the 60 fps estimates (the capture
machine ran the reference at 30–80 ms frames). No reference asset is committed.

Regenerated 2026-10-22 from `rounds.jsonl` (`python3 tools/aggregate.py rounds.jsonl distributions.json
cadence-bands.json`): invalid card detections quarantined (`distributions.json` `quarantined`), coarse DOM rows
widened by `sampling_uncertainty_ms`, flip-sound rows withdrawn. Write-up: "Revisions (2026-10-22)".
