"""CM-36 distributions. Merges analysis/<session>.jsonl (DOM + camera beats), analysis/wheel-<device>.jsonl
(wheel events) and analysis/audio-<session>.jsonl (audio cues), and writes analysis/distributions.json:
for every (device, observed speed) and beat, n / min / p10 / median / p90 / max / mean / sd in ms from
the commit (SPIN), plus result-relative and duration beats, split by outcome where the reference
branches on it. Usage: aggregate.py ANALYSIS_DIR RAW_DIR"""
import glob
import json
import os
import sys

import numpy as np

A, RAW = sys.argv[1], sys.argv[2]


def rnd(x):
    return round(float(x), 1) if abs(x) >= 100 else round(float(x), 4)


def stats(v):
    v = np.array([x for x in v if x is not None], float)
    if len(v) == 0:
        return None
    return {'n': int(len(v)), 'min': rnd(v.min()), 'p10': rnd(np.percentile(v, 10)),
            'median': rnd(np.median(v)), 'p90': rnd(np.percentile(v, 90)),
            'max': rnd(v.max()), 'mean': rnd(v.mean()),
            'sd': rnd(v.std(ddof=1)) if len(v) > 1 else 0.0}


def observed_speed(session):
    p = os.path.join(RAW, session, 'session.json')
    S = json.load(open(p))
    icon = next((i.get('speedIcon') or '' for i in S['inputs'] if i['label'] == 'speed-set'), '')
    return 'fast' if 'fast' in icon else 'normal' if 'normal' in icon else S['speed']


rows = []
for f in sorted(glob.glob(os.path.join(A, '*.jsonl'))):
    base = os.path.basename(f)
    if base.startswith(('wheel-', 'audio-', 'rounds-all', 'chips-')):
        continue
    for line in open(f):
        r = json.loads(line)
        r['speed'] = observed_speed(r['session'])
        rows.append(r)
wheel = {}
for f in glob.glob(os.path.join(A, 'wheel-*.jsonl')):
    for line in open(f):
        w = json.loads(line)
        wheel[(w['session'], w['round'])] = w
chips = {}
for f in glob.glob(os.path.join(A, 'chips-*.jsonl')):
    for line in open(f):
        c = json.loads(line)
        chips[(c['session'], c['round'])] = c
audio = {}
for f in glob.glob(os.path.join(A, 'audio-*.jsonl')):
    for line in open(f):
        a = json.loads(line)
        audio[(a['session'], a['round'])] = a

for r in rows:
    b = r['beats']
    res = b.get('result_banner')
    d = {}
    if res is not None:
        for k in ('banner_gone', 'rebet_in_start', 'rebet_in_end', 'rebet_out_start', 'rebet_out_end', 'tile_in_start',
                  'tile_in_end', 'tile_out_start', 'tile_out_end', 'cam_to_grid_start', 'cam_to_grid_end', 'credit',
                  'total_bet_cleared', 'win_amount_in_start', 'spin_tooltip'):
            if b.get(k) is not None:
                d['result+' + k] = round(b[k] - res, 1)
    for a, z, name in (('cam_to_wheel_start', 'cam_to_wheel_end', 'cam_to_wheel_duration'),
                       ('cam_to_grid_start', 'cam_to_grid_end', 'cam_to_grid_duration'),
                       ('tile_in_start', 'tile_in_end', 'tile_in_duration'),
                       ('tile_out_start', 'tile_out_end', 'tile_out_duration'),
                       ('rebet_in_start', 'rebet_in_end', 'rebet_in_duration'),
                       ('rebet_out_start', 'rebet_out_end', 'rebet_out_duration'),
                       ('rebet_in_end', 'rebet_out_start', 'rebet_hold')):
        if b.get(a) is not None and b.get(z) is not None:
            d[name] = round(b[z] - b[a], 1)
    # camera moves after the result, labelled by window (README names them per device):
    #   zoom_at_result  a move starting within -150..+600 ms of the result (phones: wheel zoom)
    #   leave_wheel     the first move starting 2.5-8.5 s after the result (desktop: back to the grid;
    #                   phones: to the payout overview on a win, to the board on a loss)
    #   final_return    a later move (phones, wins: payout overview back to the board)
    if res is not None and r.get('camera_moves'):
        mv = [(a, z) for a, z in r['camera_moves'] if a is not None]
        zoom = next(((a, z) for a, z in mv if res - 150 <= a <= res + 600), None)
        leave = next(((a, z) for a, z in mv if res + 2500 <= a <= res + 8500), None)
        fin = next(((a, z) for a, z in mv if leave and a >= leave[1] + 500), None) if leave else None
        for name, m in (('zoom_at_result', zoom), ('leave_wheel', leave), ('final_return', fin)):
            if m:
                d[f'{name}_start_after_result'] = round(m[0] - res, 1)
                d[f'{name}_duration'] = round(m[1] - m[0], 1)
    r['derived'] = d
    w = wheel.get((r['session'], r['round']))
    if w and r['device'] == 'desktop':
        # the 3/4 overview occludes and foreshortens the ball track: only the rotor is measured there
        w = {k: v for k, v in w.items() if not k.startswith('ball_')}
    if w:
        r['wheel'] = w
        if res is not None and w.get('ball_settled') is not None:
            d['ball_settled_to_result'] = round(res - w['ball_settled'], 1)
    c = chips.get((r['session'], r['round']))
    if c and res is not None:
        r['chips'] = c
        for k in ('losing_chip_fade_start_after_result', 'winning_chip_removed_after_result', 'red_chip_fade_start_after_result'):
            if c.get(k) is not None:
                d[k] = c[k]
        if c.get('losing_chip_fade_end') is not None:
            d['losing_chip_fade_end_after_result'] = round(c['losing_chip_fade_end'] - res, 1)
    a = audio.get((r['session'], r['round']))
    if a:
        r['audio'] = a
        cu = a['cues']
        ac = {k: v for k, v in cu.items() if isinstance(v, (int, float)) and not isinstance(v, bool)}
        seg = [sg for sg in cu.get('post_result_segments_rel_result', []) if 3000 <= sg[0] <= 6000]
        if seg:
            ac['win_chip_sound_after_result'] = seg[0][0]
            ac['win_chip_sound_duration'] = round(seg[0][1] - seg[0][0], 1)
        gone = b.get('banner_gone')
        if gone is not None and res is not None:
            g = gone - res
            after = [o for o, _ in cu.get('post_result_onsets_rel_result', []) if g + 1500 <= o <= g + 2600]
            if after:
                ac['button_sound_after_bets_open'] = round(after[0] - g, 1)
        if ac.get('roll_start') is not None and b.get('cam_to_wheel_start') is not None:
            ac['roll_start_minus_cam_start'] = round(ac['roll_start'] - b['cam_to_wheel_start'], 1)
        a['numeric'] = ac

with open(os.path.join(A, 'rounds-all.jsonl'), 'w') as fo:
    for r in rows:
        fo.write(json.dumps(r) + '\n')

out = {}
WHEEL_KEYS = ['rotor_w', 'rotor_decay_per_s', 'ball_first_seen', 'ball_w_first', 'ball_leave_track', 'ball_w_at_leave',
              'ball_revs_on_track_seen', 'ball_track_decay_per_s', 'ball_settled', 'ball_descent_ms',
              'ball_rel_rotor_deg_in_descent', 'ball_radial_rebounds', 'ball_revs_on_track_from_launch_est', 'ball_w_fit_at_launch']
for dev in sorted({r['device'] for r in rows}):
    for sp in ('normal', 'fast'):
        sel = [r for r in rows if r['device'] == dev and r['speed'] == sp]
        if not sel:
            continue
        g = {'rounds': len(sel), 'sessions': sorted({r['session'] for r in sel}),
             'outcomes': {o: sum(1 for r in sel if r['outcome'] == o) for o in ('win', 'loss')}}
        keys = sorted({k for r in sel for k in r['beats']})
        g['from_commit'] = {k: stats([r['beats'].get(k) for r in sel]) for k in keys}
        dk = sorted({k for r in sel for k in r['derived']})
        g['derived_all'] = {k: stats([r['derived'].get(k) for r in sel]) for k in dk}
        for o in ('win', 'loss'):
            so = [r for r in sel if r['outcome'] == o]
            g['derived_' + o] = {k: stats([r['derived'].get(k) for r in so]) for k in dk}
            g['from_commit_' + o] = {k: stats([r['beats'].get(k) for r in so]) for k in ('banner_gone', 'cam_to_grid_start', 'cam_to_grid_end', 'tile_out_start')}
        ws = [r['wheel'] for r in sel if r.get('wheel')]
        if ws:
            g['wheel'] = {k: stats([w.get(k) for w in ws]) for k in WHEEL_KEYS}
            g['wheel']['rotor_dir'] = sorted({w.get('rotor_dir') for w in ws if w.get('rotor_dir') is not None})
            g['wheel']['ball_dir'] = {str(k): sum(1 for w in ws if w.get('ball_dir') == k) for k in (-1, 0, 1)}
        au = [r for r in sel if r.get('audio')]
        if au:
            cues = sorted({k for r in au for k in r['audio']['numeric']})
            g['audio'] = {'sessions': sorted({r['session'] for r in au}),
                          'music_muted_sessions': sorted({r['session'] for r in au if 'nomusic' in r['session']})}
            for k in cues:
                g['audio'][k] = stats([r['audio']['numeric'].get(k) for r in au])
                g['audio'][k + '@music_off'] = stats([r['audio']['numeric'].get(k) for r in au if 'nomusic' in r['session']])
        out[f'{dev}/{sp}'] = g
json.dump(out, open(os.path.join(A, 'distributions.json'), 'w'), indent=1)
for k, g in out.items():
    print(k, g['rounds'], g['outcomes'], 'result', g['from_commit'].get('result_banner'))
