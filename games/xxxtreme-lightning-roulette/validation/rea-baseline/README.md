# XXXtreme Lightning Roulette: REA baseline (motion, timing, sound, scene, layout)

2026-10-21, games-local playbook §2 step 1. The write-up, method, findings, gaps and cross-checks are in
[`research/games-local/xxxtreme-lightning-roulette-rea.md`](../../../../research/games-local/xxxtreme-lightning-roulette-rea.md).

- `cadence-bands.json`: the frozen timing bands (test fixtures). `tools/check_cadence.py` checks them.
- `derived/lightning-history.json`: the demo table's 501-round lightning mix. `tools/check_history.py` checks that every
  lightning selection carries one base-value sample (doubled numbers at their first component). The `*_undoubled`
  multiplier histograms are conditional on no double strike; the yellow/chain split of doubled base values needs the raw history.
- Tool checks: `python3 tools/check_history.py`, `bash tools/test/run-all.test.sh` (a failed `run-all.sh` leaves the frozen
  outputs untouched) and `node --test tools/test/` (a still's time is its screenshot time; the real `lookdev/still.mjs` module graph links). Stills captured before
  2026-10-22 recorded the capture child's launch time, at least 500 ms before the frame; their `stills-times.json` understates.
- `derived/`: rounds, distributions, bundle facts, scene descriptors, layout, sound cues and lightning history.
- `served-config.json`, `evidence-index.json`, `reference-resources.json`: sanitized config, evidence index and resource hashes.
- `tools/`: capture drivers and analysis, as run. Several of them are adapted from CM-36's and CM-40's tools.
- `raw` (not committed) is a symlink to the private, gitignored evidence in
  `research/evidence/games-xxxtreme-lightning-roulette-rea/` of the canonical checkout.
