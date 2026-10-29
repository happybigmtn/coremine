# Dragon Tiger REA campaign, 2026-10-21

Machine-readable results of the REA deconstruction of Evolution's First Person Dragon Tiger. The
write-up, method, limits and citations are in
[`research/games-local/dragon-tiger-rea.md`](../../../../research/games-local/dragon-tiger-rea.md);
the frozen timing bands are [`../cadence-bands.json`](../cadence-bands.json).

| File | Content |
| --- | --- |
| `scene.json` | camera poses and transitions, round order, speed ratios, spots and limits, layout boxes per viewport, type and colours |
| `sound-cues.json` | every sound event: buffer, bus, gain, detune, source duration, game moment |
| `distributions.json` | per profile and outcome: n, min, p10, median, p90, max, mean, sd of each deal-anchored beat |
| `rounds.jsonl` | every analysed round: DOM, audio and video beats, raw cue list |
| `evidence-index.json` | sanitized index (path, bytes, SHA-256) of the private captures in `research/evidence/games-dragon-tiger-rea/` (gitignored) and per-session quality |
| `reference-resources.json` | SHA-256 of the reference resources kept; input to `scripts/check-reference-assets --index` |
| `tools/` | capture drivers (Node, CDP) and analysis (Python), as run |

Rebuild the bands from the private captures (analysis venv with `tools/requirements.txt`):

    for d in desktop-normal-c1 desktop-normal2-c1 portrait-normal-c1 landscape-normal-c1 small-normal-c1; do
      python tools/video.py $E/raw/$d; python tools/audio.py $E/raw/$d; python tools/analyse.py $E/raw/$d; done
    python tools/video.py $E/raw/desktop-free-c1; python tools/audio.py $E/raw/desktop-free-c1; python tools/analyse.py $E/raw/desktop-free-c1 --free
    python tools/aggregate.py $E/aggregate $E/raw/{desktop-normal-c1,desktop-normal2-c1,desktop-free-c1,portrait-normal-c1,landscape-normal-c1,small-normal-c1}

with `E=research/evidence/games-dragon-tiger-rea`.

## Tool version `2026-10-22.dt19` (DT-19)

Every record and `../cadence-bands.json` carry `tools_version`. This version changes four things:

- **A deal-start anchor needs the whole card sequence.** `analyse.py` admits `deal_start` only from a
  complete ordered sequence: Dragon slide, Dragon flip, Tiger slide, Tiger flip (free hand: Dragon
  slide, Tiger slide). A partial sequence cannot say which card a lone cue belongs to. Such a round keeps
  its DOM, video and commit-anchored beats, its card cues move to `card_cues_detected`, and
  `deal_start_source` gives the exclusion reason. The bands list those rounds under
  `excluded_from_deal_anchor`.
- **Durations need no deal anchor.** `aggregate.py` computes the duration rows from the
  commit-relative values, so `hud_out_duration` and the phone profiles' duration rows now appear.
- **A free hand's window runs to the next input.** A bet hand's window still closes 1.5 s before the
  next DEAL, for the REBET preparation.
- **Result text keeps its word breaks.** `observer.js` no longer deletes ordinary spaces. Its `clean`
  normaliser is exposed for `tools/test_tools.py`.

**How the committed outputs were regenerated.** The private captures in
`research/evidence/games-dragon-tiger-rea/` were not on this node. `rounds.jsonl`, `distributions.json`
and `../cadence-bands.json` were therefore re-aggregated from the committed per-round records:

    python tools/aggregate.py --from-rounds rounds.jsonl .

with numpy 2.5.4. This applies `analyse.reanchor`, the same admission rule, to each recorded card
sequence. It excluded `desktop-normal2-c1` rounds 6 and 12 (no Tiger cues) and round 13 (no Dragon
slide; it already had no anchor) from the deal-anchored rows. The re-aggregation was checked first:
with the old tools, it reproduces the 2026-10-21 `distributions.json`, `rounds.jsonl` and bands byte
for byte. The free-hand window and observer changes take effect only on a fresh analysis of the
captures. The committed free-hand rows still use the old 1.5 s cut. Its `hud_in_end` row therefore
still rests on one sample.

Checks: `python -m unittest discover -s tools -p 'test_*.py'` (synthetic sessions, no capture needed;
the observer check needs `node`).
