#!/usr/bin/env python3
"""aggregate.py CAMPAIGN_RAW_DIR OUT_DIR -- freeze the Dream Catcher cadence bands.

Reads every timed session's rounds.json (analyse.py) and audio.json (audio.py) under raw/ (smoke, explore and
aborted runs excluded) and writes:
  OUT_DIR/cadence-bands.json   every beat's observed range per Playback Rate and device, its anchor, kind,
                               tolerance and, where the shipped bundle states one, the configured value
  OUT_DIR/rounds.jsonl         one record per round (the per-round beats the bands are computed from)
"""
import sys, os, json, glob
import numpy as np
raw, outd = sys.argv[1:3]
TOL = {'dom': 50, 'video': 100, 'audio': 150}
CONF = {  # configured values from the shipped bundles (bundle-facts.json), ms
  ('normal', 'cam_to_wheel_duration'): 3000, ('fast', 'cam_to_wheel_duration'): 1200, ('slow', 'cam_to_wheel_duration'): 7500,
  ('normal', 'cam_to_overview_duration'): 1550, ('fast', 'cam_to_overview_duration'): 600, ('slow', 'cam_to_overview_duration'): 2500,
  ('*', 'rebet'): 1200, ('*', 'mult_countdown'): 5000,
}
sessions = sorted(d for d in glob.glob(os.path.join(raw, '*-c*')) if os.path.exists(os.path.join(d, 'rounds.json')))
recs = []
for d in sessions:
    R = json.load(open(os.path.join(d, 'rounds.json')))
    A = {a['round']: a for a in json.load(open(os.path.join(d, 'audio.json')))['rounds']} if os.path.exists(os.path.join(d, 'audio.json')) else {}
    S = json.load(open(os.path.join(d, 'session.json')))
    music_muted = any(i['label'] == 'music-muted' and i.get('muted') for i in S['inputs'])
    for b in R:
        if b['stop'] is None or b['stop'] < 2500: continue  # no stop seen, or a stale history change: not a timed round
        b = dict(b); b['music_muted'] = music_muted
        cm = b.get('cam_moves') or []
        tw = next((m for m in cm if -200 <= m[0] <= 1500), None)
        b['cam_to_wheel'] = tw
        if b['stop'] is not None:
            # the return flight: union of the tight segments that start within 1 s of the stop and end before
            # stop + 1 s + 1.5 x the configured flight (later segments are the win-lighting animation, not the camera)
            cfg = {'normal': 1550, 'fast': 600, 'slow': 2500}[b['speed']]
            segs_ = [m for m in (b.get('cam_moves_tight') or []) if b['stop'] - 300 <= m[0] <= b['stop'] + 1000 and m[1] <= b['stop'] + 1000 + 1.5 * cfg]
            ov = [segs_[0][0], segs_[-1][1]] if segs_ else None
            b['cam_to_overview'] = ov
        a = A.get(b['round']) or {}
        b['audio'] = a
        st = b['stops']
        if len(st) > 1: b['multiplier_gaps'] = [round(st[i + 1] - st[i], 1) for i in range(len(st) - 1)]
        recs.append(b)
def stats(v):
    v = [x for x in v if x is not None]
    if not v: return None
    a = np.array(v, float)
    return {'n': len(v), 'min': round(float(a.min()), 1), 'p10': round(float(np.percentile(a, 10)), 1), 'median': round(float(np.median(a)), 1), 'p90': round(float(np.percentile(a, 90)), 1), 'max': round(float(a.max()), 1)}
def rel(b, k, anchor):
    v = b.get(k)
    if v is None: return None
    return v if anchor == 'commit' else (v - b['stop'] if b['stop'] is not None else None)
BEATS = [  # cue, beat, getter, anchor, kind, branches
  ('Commit', 'spin_accepted', lambda b: b['spin_accepted'], 'commit', 'dom', 'all'),
  ('Board leaves', 'grid_out_start', lambda b: b['grid_out_start'], 'commit', 'dom', 'all'),
  ('Board leaves', 'grid_out_end', lambda b: b['grid_out_end'], 'commit', 'dom', 'all'),
  ('Camera to wheel', 'cam_to_wheel_start', lambda b: b['cam_to_wheel'] and b['cam_to_wheel'][0], 'commit', 'video', 'all'),
  ('Camera to wheel', 'cam_to_wheel_end', lambda b: b['cam_to_wheel'] and b['cam_to_wheel'][1], 'commit', 'video', 'all'),
  ('Camera to wheel', 'cam_to_wheel_duration', lambda b: b['cam_to_wheel'] and b['cam_to_wheel'][1] - b['cam_to_wheel'][0], 'duration', 'video', 'all'),
  ('Spin', 'spin_start_sound', lambda b: (b['audio'] or {}).get('first_onset'), 'commit', 'audio', 'all'),
  ('Wheel stops', 'stop', lambda b: b['stop'], 'commit', 'dom', 'single'),
  ('Wheel stops', 'first_stop', lambda b: b['stops'][0] if b['stops'] else None, 'commit', 'dom', 'multiplier'),
  ('Wheel stops', 'pointer_last_snap', lambda b: (b['audio'] or {}).get('last_snap_rel_stop'), 'stop', 'audio', 'single'),
  ('Wheel stops', 'snap_interval_median', lambda b: ((b['audio'] or {}).get('snap_interval_ms') or {}).get('median'), 'duration', 'audio', 'all'),
  ('Wheel stops', 'snap_interval_min', lambda b: ((b['audio'] or {}).get('snap_interval_ms') or {}).get('min'), 'duration', 'audio', 'all'),
  ('Result', 'settle', lambda b: None if b['settle'] is None or b['stop'] is None else b['settle'] - b['stop'], 'stop', 'dom', 'all'),
  ('Result', 'result_sound', lambda b: (b['audio'] or {}).get('result_onset_rel_stop'), 'stop', 'audio', 'all'),
  ('Result', 'spin_button_hidden', lambda b: None if b['spin_button_hidden'] is None else b['spin_button_hidden'] - b['stop'], 'stop', 'dom', 'all'),
  ('Camera to overview', 'cam_to_overview_start', lambda b: b.get('cam_to_overview') and b['cam_to_overview'][0] - b['stop'], 'stop', 'video', 'all'),
  ('Camera to overview', 'cam_to_overview_end', lambda b: b.get('cam_to_overview') and b['cam_to_overview'][1] - b['stop'], 'stop', 'video', 'all'),
  ('Camera to overview', 'cam_to_overview_duration', lambda b: b.get('cam_to_overview') and b['cam_to_overview'][1] - b['cam_to_overview'][0], 'duration', 'video', 'all'),
  ('Bets open', 'rebet', lambda b: None if b['rebet'] is None else b['rebet'] - b['stop'], 'stop', 'dom', 'all'),
  ('Win message', 'win_on', lambda b: None if b['win_on'] is None else b['win_on'] - b['stop'], 'stop', 'dom', 'win'),
  ('Win message', 'win_off', lambda b: None if b['win_off'] is None else b['win_off'] - b['stop'], 'stop', 'dom', 'win'),
  ('Win message', 'win_visible', lambda b: None if b['win_on'] is None or b['win_off'] is None else b['win_off'] - b['win_on'], 'duration', 'dom', 'win'),
  ('Board returns', 'grid_back_start', lambda b: None if b['grid_back_start'] is None else b['grid_back_start'] - b['stop'], 'stop', 'dom', 'all'),
  ('Board returns', 'grid_back_end', lambda b: None if b['grid_back_end'] is None else b['grid_back_end'] - b['stop'], 'stop', 'dom', 'all'),
  ('Multiplier', 'mult_timer_on', lambda b: b['mult_timer_on'] - b['stops'][0], 'first_stop', 'dom', 'multiplier'),
  ('Multiplier', 'mult_countdown', lambda b: b['mult_respin'] - b['mult_timer_on'], 'duration', 'dom', 'multiplier'),
  ('Multiplier', 'mult_respin', lambda b: b['mult_respin'] - b['stops'][0], 'first_stop', 'dom', 'multiplier'),
  ('Multiplier', 'mult_second_spin', lambda b: b['stops'][1] - b['mult_respin'], 'duration', 'dom', 'multiplier'),
  ('Multiplier', 'mult_stop_to_stop', lambda b: (b.get('multiplier_gaps') or [None])[0], 'duration', 'dom', 'multiplier'),
]
def branch_ok(b, br):
    if br == 'all': return True
    if br == 'single': return not b['multipliers']
    if br == 'multiplier': return bool(b['multipliers'])
    if br == 'win': return b['win_on'] is not None and not b['multipliers']
    return True
profiles = {}
for sp in ('normal', 'fast', 'slow'):
    for dev in ('desktop', 'portrait'):
        rs = [b for b in recs if b['speed'] == sp and b['device'] == dev]
        if not rs: continue
        rows = []
        for cue, beat, g, anchor, kind, br in BEATS:
            sel = [b for b in rs if branch_ok(b, br)]
            if kind == 'audio': sel = [b for b in sel if b['music_muted']] or sel
            vals = []
            for b in sel:
                try: vals.append(g(b))
                except Exception: vals.append(None)
            s = stats(vals)
            if not s: continue
            row = {'cue': cue, 'beat': beat, 'branch': br, 'anchor': anchor, 'kind': kind, 'observed': s, 'tolerance_ms': TOL[kind]}
            cfg = CONF.get((sp, beat), CONF.get(('*', beat)))
            if cfg is not None: row['configured'] = cfg
            if kind == 'audio': row['source'] = 'music-bus-muted sessions' if any(b['music_muted'] for b in sel) else 'default mix (music on)'
            rows.append(row)
        brs = {}
        for b in rs: brs[b['branch'] if not b['multipliers'] else 'multiplier'] = brs.get(b['branch'] if not b['multipliers'] else 'multiplier', 0) + 1
        profiles.setdefault({'slow': 'relax'}.get(sp, sp), {})[dev] = {'rounds': len(rs), 'branches': brs, 'sessions': sorted({b['session'] for b in rs}), 'beats': rows}
mult = [b for b in recs if b['multipliers']]
out = {
  'schema_version': 1,
  'campaign': 'games-dream-catcher-rea (2026-10-21)',
  'reference': 'Evolution First Person Dream Catcher public demo (table rng-dreamcatcher), game bundle rngmoneywh.horizon.a6d78ca3.js, 3D bundle rngdc.branding.standard.2978441f.js',
  'clock': 'ms. anchor commit = the SPIN input (epoch); anchor stop = the history row changing (the wheel\'s final stop, the same rAF frame as the TOTAL BET/LAST WIN change); duration = end - start of the same beat. Page clock for DOM, screencast compositor time for video, null-sink capture wall clock for audio (raw, Chromium output latency not removed).',
  'playback_rates': {'fast': 'Fast', 'normal': 'Normal (the default on a fresh profile)', 'relax': 'Relax (internal speed mode "slow")'},
  'branches': {'single': 'rounds whose outcome is a number (one spin)', 'win': 'number rounds with a winning bet', 'no-win': 'number rounds with no winning bet', 'multiplier': 'rounds whose first stop is 2X or 7X (re-spin with the book retained)'},
  'tolerance_ms': TOL,
  'check': 'a timing test passes when an EDGE beat falls inside [min - tol, max + tol] of its row; configured values come from the shipped bundles (bundle-facts.json) and are the target where the observed band is wide',
  'profiles': profiles,
  'multiplier_rounds': [{'session': b['session'], 'round': b['round'], 'speed': b['speed'], 'device': b['device'], 'outcomes_newest_first': b['outcomes'], 'stops_ms_from_commit': b['stops'], 'gaps_ms': b.get('multiplier_gaps'), 'cam_moves': b['cam_moves'], 'win': b['win_text']} for b in mult],
}
os.makedirs(outd, exist_ok=True)
json.dump(out, open(os.path.join(outd, 'cadence-bands.json'), 'w'), indent=1)
with open(os.path.join(outd, 'rounds.jsonl'), 'w') as f:
    for b in recs: f.write(json.dumps(b) + '\n')
for p, devs in profiles.items():
    for dev, x in devs.items():
        print(p, dev, x['rounds'], x['branches'])
        for r in x['beats']: print('   ', r['beat'], r['branch'], r['anchor'], r['observed']['n'], r['observed']['min'], r['observed']['median'], r['observed']['max'], r.get('configured', ''))
print('multiplier rounds', len(mult))
