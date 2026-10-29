#!/usr/bin/env python3
"""Freeze the cadence bands (cadence-bands.json) and distributions from rounds.jsonl.

aggregate.py ROUNDS_JSONL OUT_BANDS_JSON OUT_DIST_JSON
A beat passes an EDGE timing test when it falls inside [min - tolerance, max + tolerance] of its row
(tolerance: DOM 50 ms, video 100 ms, audio 150 ms; CM-36's convention). Anchors: commit = the SPIN
input; result = the result tile appearing (DOM); duration = end minus start of the same move.
Branches: lightning = base (yellow only) / chain (red chain strikes, no double) / double (gold double
strike present); outcome = win / loss for the stake on Red plus 17.
"""
import json, sys
import numpy as np
rows = [json.loads(l) for l in open(sys.argv[1])]
TOL = {'dom': 50, 'video': 100, 'audio': 150}
# CM-36's tolerances assume 17 ms game frames; this campaign's game frames were slower (shared machine under
# heavy load: desktop p50 43-60 ms, phone p50 88-116 ms, evidence-index.json sessions), so DOM and video rows get
# one extra phone/desktop frame of tolerance.
TOLD = {'desktop': {'dom': 100, 'video': 150, 'audio': 150}, 'portrait': {'dom': 150, 'video': 200, 'audio': 150}, 'landscape': {'dom': 150, 'video': 200, 'audio': 150}}
CONF = {  # configured values from derived/bundle-facts.json (module 26636 and the fb table), ms
  ('normal', 'cam_out_duration'): 1500, ('fast', 'cam_out_duration'): 1500,
  ('normal', 'cam_back_duration'): 1000, ('fast', 'cam_back_duration'): 500,
  ('normal', 'cam_payout_duration'): 1800, ('fast', 'cam_payout_duration'): 1800,
}
def lk(r):
    o = r.get('outcome') or {}
    return 'double' if o.get('double_n') else 'chain' if o.get('chain_n') else 'base'
def dist(v):
    v = np.array(sorted(v), float)
    return {'n': int(len(v)), 'min': round(float(v[0]), 1), 'p10': round(float(np.percentile(v, 10)), 1), 'median': round(float(np.median(v)), 1), 'p90': round(float(np.percentile(v, 90)), 1), 'max': round(float(v[-1]), 1), 'mean': round(float(v.mean()), 1), 'sd': round(float(v.std()), 1)}
def audio_beats(r):
    a = r.get('audio'); b = r['beats']
    if not a or a.get('silent'): return {}
    on = [o for o in a['onsets'] if o[1] >= 12]; res = b['result']; out = {}
    c = [o for o in on if 100 <= o[0] <= 500]
    if c: out['spin_click_sound'] = c[0][0]
    ch = [o for o in on if 450 <= o[0] <= 1300]
    if ch: out['lightning_charging_sound'] = max(ch, key=lambda o: o[1])[0]
    imp = [o for o in on if res - 6000 <= o[0] <= res - 250]
    if imp:
        out['first_ball_impact_sound'] = imp[0][0]
        out['last_ball_impact_rel_result'] = round(imp[-1][0] - res, 1)
    rs = [o for o in on if res - 250 <= o[0] <= res + 250]
    if rs: out['result_sound_rel_result'] = round(max(rs, key=lambda o: o[1])[0] - res, 1)
    if r['outcome_dom'] == 'win':
        w = [o for o in on if res + 1000 <= o[0] <= res + 6000]
        if w: out['win_chip_sound_rel_result'] = round(max(w, key=lambda o: o[1])[0] - res, 1)
    return out
BEATS = [  # (cue, beat, anchor, kind, branch key)
  ('Commit', 'gather_visible', 'commit', 'video', None),
  ('Camera to overview', 'cam_out_start', 'commit', 'video', None),
  ('Camera to overview', 'cam_out_end', 'commit', 'video', None),
  ('Camera to overview', 'cam_out_duration', 'duration', 'video', None),
  ('Tombstones', 'tombstones_rise_start', 'commit', 'video', 'lightning'),
  ('Tombstones', 'tombstones_rise_end', 'commit', 'video', 'lightning'),
  ('Result', 'result', 'commit', 'dom', 'lightning'),
  ('Result', 'result', 'commit', 'dom', None),
  ('Credit', 'credit', 'result', 'dom', None),
  ('Rebet window', 'rebet_in_start', 'result', 'dom', None),
  ('Rebet window', 'rebet_in_duration', 'duration', 'dom', None),
  ('Rebet window', 'rebet_hold', 'duration', 'dom', None),
  ('Rebet window', 'rebet_out_start', 'result', 'dom', None),
  ('Rebet window', 'rebet_out_end', 'result', 'dom', None),
  ('Payout camera', 'cam_payout_start', 'result', 'video', 'outcome'),
  ('Payout camera', 'cam_payout_duration', 'duration', 'video', 'outcome'),
  ('Camera to grid', 'cam_back_start', 'result', 'video', 'outcome'),
  ('Camera to grid', 'cam_back_duration', 'duration', 'video', 'outcome'),
  ('Bets open', 'bets_open', 'result', 'dom', 'outcome'),
  ('Bets open', 'spin_tooltip', 'result', 'dom', None),
  ('Sound', 'spin_click_sound', 'commit', 'audio', None),
  ('Sound', 'lightning_charging_sound', 'commit', 'audio', None),
  ('Sound', 'first_ball_impact_sound', 'commit', 'audio', 'lightning'),
  ('Sound', 'last_ball_impact_rel_result', 'result', 'audio', None),
  ('Sound', 'result_sound_rel_result', 'result', 'audio', None),
  ('Sound', 'win_chip_sound_rel_result', 'result', 'audio', None),
]
def value(r, beat, anchor):
    b = dict(r['beats']); b.update(audio_beats(r))
    if beat == 'cam_out_duration' and b.get('cam_out_end') is not None: return b['cam_out_end'] - b['cam_out_start']
    if beat == 'cam_back_duration' and b.get('cam_back_end') is not None: return b['cam_back_end'] - b['cam_back_start']
    if beat == 'cam_payout_duration' and b.get('cam_payout_end') is not None: return b['cam_payout_end'] - b['cam_payout_start']
    if beat == 'rebet_in_duration' and b.get('rebet_in_end') is not None: return b['rebet_in_end'] - b['rebet_in_start']
    if beat == 'rebet_hold' and b.get('rebet_out_start') is not None and b.get('rebet_in_end') is not None: return b['rebet_out_start'] - b['rebet_in_end']
    v = b.get(beat)
    if v is None: return None
    if anchor == 'result' and not beat.endswith('_rel_result'): return v - b['result']
    return v
profiles = {}; dists = {}
for sp in sorted({r['speed'] for r in rows}):
    for dev in sorted({r['device'] for r in rows}):
        R = [r for r in rows if r['speed'] == sp and r['device'] == dev]
        if not R: continue
        prof = {'rounds': len(R), 'sessions': sorted({r['session'] for r in R}), 'outcomes': {k: sum(1 for r in R if r['outcome_dom'] == k) for k in ('win', 'loss')},
                'lightning_branches': {k: sum(1 for r in R if lk(r) == k) for k in ('base', 'chain', 'double')}, 'beats': []}
        for cue, beat, anchor, kind, br in BEATS:
            groups = {'all': R} if br is None else ({k: [r for r in R if lk(r) == k] for k in ('base', 'chain', 'double')} if br == 'lightning' else {k: [r for r in R if r['outcome_dom'] == k] for k in ('win', 'loss')})
            for g, rr in groups.items():
                v = [x for x in (value(r, beat, anchor) for r in rr) if x is not None]
                if not v: continue
                row = {'cue': cue, 'beat': beat, 'branch': g, 'anchor': anchor, 'kind': kind, 'observed': {k: dist(v)[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOLD[dev][kind]}
                if (sp, beat) in CONF: row['configured'] = CONF[(sp, beat)]
                prof['beats'].append(row)
                dists[f'{sp}/{dev}/{beat}/{g}'] = dist(v)
        # planned XXXtreme timeline vs observed tombstone rise (residual = constant offset if the model holds)
        res = [r['beats']['tombstones_rise_start'] - r['planned']['tombstones'] for r in R if r.get('planned') and r['beats'].get('tombstones_rise_start') is not None]
        resk = {k: [r['beats']['tombstones_rise_start'] - r['planned']['tombstones'] for r in R if r.get('planned') and lk(r) == k and r['beats'].get('tombstones_rise_start') is not None] for k in ('base', 'chain', 'double')}
        prof['tombstone_minus_planned'] = {k: dist(v) for k, v in resk.items() if v}
        spin = [r['beats']['result'] - r['beats']['tombstones_rise_start'] for r in R if r['beats'].get('tombstones_rise_start') is not None]
        if spin: prof['tombstones_to_result'] = dist(spin)
        profiles.setdefault(sp, {})[dev] = prof
out = {'schema_version': 1, 'game': 'xxxtreme-lightning-roulette', 'campaign': 'games-local REA deconstruction 2026-10-21',
       'clock': 'ms; anchor commit = the SPIN input, result = the result tile appearing (DOM), duration = end - start of one move; page epoch clock for DOM, compositor frame time for video, capture packet wall clock for audio (raw; a sound started on the frame of a DOM change records about 30-40 ms later)',
       'tolerance_ms': TOLD, 'tolerance_note': 'per device and kind; CM-36 used dom 50 / video 100 / audio 150 at 17 ms frames; one game frame of this campaign is added to DOM and video', 'check': 'an EDGE beat passes when it falls inside [min - tolerance_ms, max + tolerance_ms] of the row for its speed, device and branch',
       'branches': {'lightning': 'base = yellow strikes only; chain = red chain strikes and no double; double = a gold double strike', 'outcome': 'win / loss of the 0.10 Red + 0.10 straight 17 book'},
       'configured': {
         'source': 'game bundle rngroulett.horizon.preview.b2b301e5.js (derived/bundle-facts.json: timing.xxxtreme_lightning_timeline_fb, timing.module_26636)',
         'xxxtreme_lightning_timeline_ms': {'note': 'one table for every Playback Rate; events run in sequence, each starting at the previous end plus its delay (negative = overlap)',
           'yellowGatheringDuration': 1500, 'yellowStrikeDuration': 500, 'yellowStrikeDelay': -250, 'yellowBetSpotHighlightDelay': -400, 'yellowMultiplierShowDelay': 50,
           'beforeChainAnimationDelay': 1500, 'beforePreChainSoundDelay': -500, 'redChainStrikeDuration': 400, 'redChainStrikeDelay': -100, 'redChainShowMultiplierDelay': -50,
           'redChainHighlightBetSpotDuration': 400, 'redChainHighlightBetSpotDelay': -300, 'doubleGatheringDuration': 1500, 'doubleGatheringDelay': 1500, 'doubleStrikeDuration': 500,
           'doubleStrikeDelay': 250, 'doublesBetSpotHighlightDelay': -300, 'doublesShowMultiplierDelay': 50, 'hideLogoOnWallDelay': 250, 'tombstoneDelayWhenNoDoubles': 2000,
           'tombstoneDelayWithDoubles': 200, 'animateMultipliersDelay': 2000, 'phoneCameraDelay': 2000},
         'extra_spin_after_lightning_s': {'normal': 4, 'fast': 0, 'note': 'initial spin duration = lightning timeline total / 1000 + this (kb table); min and max set equal'},
         'camera_s': {'normal': {'bettingGridToWheelLightningDuration': 1.5, 'wheelOrOverviewToBettingGridDuration': 1.0, 'wheelToPayoutDuration': 1.8, 'wheelToPayoutLightningDelay': 1},
                      'fast': {'bettingGridToWheelLightningDuration': 1.5, 'wheelOrOverviewToBettingGridDuration': 0.5, 'wheelToPayoutDuration': 1.8, 'wheelToPayoutLightningDelay': 1}},
         'rounds_s': {'normal': {'winningAnimationDuration': 4, 'rebetDialogueShowingDuration': 4, 'losingChipsFadeOutDelay': 3}, 'fast': {'winningAnimationDuration': 0.7, 'rebetDialogueShowingDuration': 3, 'losingChipsFadeOutDelay': 2}}},
       'branch_mix': 'derived/lightning-history.json (the demo table\'s newest 501 rounds: base 52%, chain 17%, double 31%)',
       'profiles': profiles}
json.dump(out, open(sys.argv[2], 'w'), indent=1)
json.dump(dists, open(sys.argv[3], 'w'), indent=1)
for sp, d in profiles.items():
    for dev, p in d.items(): print(sp, dev, p['rounds'], p['lightning_branches'], p['outcomes'], len(p['beats']), 'rows')
