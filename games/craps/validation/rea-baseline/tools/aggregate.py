#!/usr/bin/env python3
"""aggregate.py ANALYSIS_DIR OUT_DISTRIBUTIONS OUT_CADENCE_BANDS
Distributions (n, min, p10, median, p90, max, mean, sd) of every beat per device and branch, and the
frozen cadence bands that EDGE's craps tests assert against. Standard library only."""
import copy, glob, json, os, statistics as st, sys


def incomplete_camera_samples(rows):
    """Strip the end of every camera move that was cut off by the observation boundary, in place.

    A cut-off move's last frame is where the recording stopped, not where the camera arrived, so it cannot
    establish an end time or a duration. The onset was observed and is kept. analyse.py flags such moves
    (cam_out_incomplete / cam_back_incomplete) and records the screencast end (video_end_ms). Rows analysed
    before that carry no video_end_ms: there the driver stopped the screencast as soon as the session's final
    roll's message cleared, mid-return, so the final roll's camera return is treated as cut off."""
    last = {}
    for r in rows: last[r['session']] = max(last.get(r['session'], r['round']), r['round'])
    out = []
    for r in rows:
        for move, ms_keys, mr_keys in (('cam_out', ('cam_out_end', 'dice_motion_first'), ()),
                                       ('cam_back', ('cam_back_end',), ('cam_back_end',))):
            if r.get(move + '_incomplete'): reason = 'flagged incomplete by analyse.py'
            elif move == 'cam_back' and 'video_end_ms' not in r and r['round'] == last[r['session']] and 'cam_back_end' in r['ms']:
                reason = 'final roll of a session recorded before the screencast boundary was kept (the recording stopped when the message cleared)'
            else: continue
            dropped = {k: r['ms'][k] for k in ms_keys if k in r['ms']}
            for k in ms_keys: r['ms'].pop(k, None)
            for k in mr_keys: r['ms_from_result'].pop(k, None)
            if dropped or r.get(move + '_incomplete'):
                out.append({'session': r['session'], 'round': r['round'], 'move': move, 'reason': reason, **({'dropped_ms': dropped} if dropped else {})})
    return out

DEVICES = {
    'desktop': 'desktop 1440x900 (headless GPU Chromium, CDP screencast, null-sink audio, Music bus muted)',
    'portrait': 'phone portrait 390x844 DPR 3, touch, Android Chrome UA (browser-level emulation; screencast 4-15 fps under load)',
    'small': 'desktop 1024x768 (same browser; default mix with music)',
}
def dist(v):
    v = sorted(v)
    if not v: return None
    q = lambda p: v[min(len(v) - 1, max(0, int(round(p * (len(v) - 1)))))]
    return {'n': len(v), 'min': v[0], 'p10': q(0.1), 'median': st.median(v), 'p90': q(0.9), 'max': v[-1],
            'mean': round(st.mean(v), 1), 'sd': round(st.pstdev(v), 1)}

def audio_feats(r):
    on = [o for o in (r.get('audio_onsets') or []) if o[1] >= 80]
    if r.get('audio_onsets') is None: return {}
    res = r['ms']['result']; bo = r['ms'].get('bets_open', res + 4500)
    f = {}
    a = [t for t, _, _ in on if 0 <= t <= 700]
    if a: f['press_sound'] = a[0]
    dice = [t for t, _, _ in on if 1000 <= t <= res - 150]
    if dice:
        f['dice_first_impact'] = dice[0]; f['dice_last_impact_to_result'] = res - dice[-1]; f['dice_impacts'] = len(dice)
    b = [t - res for t, _, _ in on if res - 250 <= t <= res + 1000]
    if b: f['result_sound'] = b[0]
    c = [t - res for t, _, _ in on if res + 2500 <= t <= bo + 300]
    if c: f['late_sound'] = c[0]
    return f

BEATS = [  # (cue, beat, anchor, kind, source key)
    ('Commit', 'press_feedback', 'commit', 'dom', ('ms', 'press')),
    ('HUD out', 'footer_out_start', 'commit', 'dom', ('ms', 'footer_out_start')),
    ('HUD out', 'footer_out_end', 'commit', 'dom', ('ms', 'footer_out_end')),
    ('Camera to roll view', 'cam_out_start', 'commit', 'video', ('ms', 'cam_out_start')),
    ('Camera to roll view', 'cam_out_end', 'commit', 'video', ('ms', 'cam_out_end')),
    ('Camera to roll view', 'cam_out_duration', 'duration', 'video', ('dur', 'cam_out')),
    ('Throw', 'dice_first_seen_moving', 'commit', 'video', ('ms', 'dice_motion_first')),
    ('Throw', 'press_sound', 'commit', 'audio', ('aud', 'press_sound')),
    ('Throw', 'dice_first_impact_sound', 'commit', 'audio', ('aud', 'dice_first_impact')),
    ('Dice at rest', 'dice_last_impact_sound_to_result', 'duration', 'audio', ('aud', 'dice_last_impact_to_result')),
    ('Result', 'result', 'commit', 'dom', ('ms', 'result')),
    ('Result', 'message_in', 'result', 'dom', ('mr', 'message_in')),
    ('Result', 'total_in_end', 'result', 'dom', ('mr', 'total_in_end')),
    ('Result', 'result_sound', 'result', 'audio', ('aud', 'result_sound')),
    ('Credit', 'credit', 'result', 'dom', ('mr', 'credit')),
    ('Credit', 'win_amount_in_end', 'result', 'dom', ('mr', 'win_amount_in_end')),
    ('Credit', 'last_win_label', 'result', 'dom', ('mr', 'last_win_label')),
    ('Message out', 'message_out_start', 'result', 'dom', ('mr', 'message_out_start')),
    ('Message out', 'message_out_end', 'result', 'dom', ('mr', 'message_out_end')),
    ('HUD in', 'footer_in_label', 'result', 'dom', ('mr', 'footer_in_label')),
    ('HUD in', 'footer_in_start', 'result', 'dom', ('mr', 'footer_in_start')),
    ('Bets open', 'bets_open', 'result', 'dom', ('mr', 'bets_open')),
    ('Bets open', 'promo_bubble', 'result', 'dom', ('mr', 'promo_bubble')),
    ('Bets open', 'late_sound', 'result', 'audio', ('aud', 'late_sound')),
    ('Camera to betting', 'cam_back_start', 'result', 'video', ('mr', 'cam_back_start')),
    ('Camera to betting', 'cam_back_end', 'result', 'video', ('mr', 'cam_back_end')),
    ('Camera to betting', 'cam_back_duration', 'duration', 'video', ('dur', 'cam_back')),
    ('Cycle', 'cycle_commit_to_bets_open', 'commit', 'dom', ('ms', 'bets_open')),
]
CONFIG = {  # shipped bundle rngcraps.5312a8ba.js, webpack module 21618 (camera targets) and the 3D puck class
    'cam_out_duration': {'desktop': 1200, 'small': 1200, 'portrait': 800, 'note': 'desktop/landscape: rollResult.animateFrom.betting 1.2 s SineEase in-out; phone portrait: rollResultZoom.animateFrom.betting 0.8 s'},
    'cam_back_duration': {'desktop': 1500, 'small': 1500, 'portrait': 1500, 'note': 'betting.animateFrom.rollResult 1.5 s SineEase in-out (all devices)'},
}
TOL = {'dom': 50, 'video': 100, 'audio': 150}
TOL_PHONE_VIDEO = 200

def value(r, src, af):
    kind, key = src
    if kind == 'ms': return r['ms'].get(key)
    if kind == 'mr': return r['ms_from_result'].get(key)
    if kind == 'aud': return af.get(key)
    if kind == 'dur':
        if key == 'cam_out' and 'cam_out_start' in r['ms'] and 'cam_out_end' in r['ms']:
            return r['ms']['cam_out_end'] - r['ms']['cam_out_start']
        if key == 'cam_back' and 'cam_back_start' in r['ms_from_result'] and 'cam_back_end' in r['ms_from_result']:
            return r['ms_from_result']['cam_back_end'] - r['ms_from_result']['cam_back_start']
    return None

def build(rows):
    """(distributions, cadence bands) from analysed rows (analyse.py output)."""
    rows = copy.deepcopy(rows)
    # the driver's own banner flag can miss the banner (it polls); the observer's YOU WIN line is the authority
    for r in rows: r['win'] = bool(r['win'] or 'win_amount_in_end' in r['ms'])
    # a roll cannot resolve in under 2.5 s (HUD out, camera move and the throw come first): such a row is a
    # misattributed history update (the driver's previous roll still settling) and is excluded, with a record
    EXCLUDED = [{'session': r['session'], 'round': r['round'], 'result_ms': r['ms']['result']} for r in rows if r['ms']['result'] < 2500]
    INCOMPLETE = incomplete_camera_samples(rows)
    rows = [r for r in rows if r['ms']['result'] >= 2500]
    D = {'rows': len(rows), 'devices': {}}
    C = {'schema_version': 1, 'excluded_rows': EXCLUDED, 'incomplete_camera_samples': INCOMPLETE, 'campaign': 'games-craps-rea (2026-10-21)', 'reference': 'First Person Craps, demo table RngCraps00000001, bundle rngcraps.5312a8ba.js',
         'clock': 'ms; anchor commit = the ROLL press (CDP input), result = the roll-history strip updating with the new total (DOM; the result message appears in the same frame), duration = end minus start of the same move; page clock (epoch) for DOM, compositor frame time for video, capture packet wall clock for audio (recorded about 30-40 ms after the page event that starts a sound)',
         'tolerance_ms': {**TOL, 'video_phone': TOL_PHONE_VIDEO},
         'check': 'a timing test passes when an EDGE beat falls inside [min - tol, max + tol] of its row',
         'playback_rates': {'offered': ['normal'], 'evidence': 'no speed control in Settings (desktop window or phone drawer); the shipped help config overrides the SpeedMode chapter to false (rngcraps bundle, help chapter overrides: SpeedMode !1); the only acceleration is the client\'s own portrait camera pan (isFastRolling) and the Shoot dice sling, neither of which changes the roll cadence'},
         'profiles': {'normal': {}}}
    for dev in DEVICES:
        rr = [r for r in rows if r['device'] == dev]
        if not rr: continue
        dd = {}; prof = {'device': DEVICES[dev], 'rounds': len(rr), 'outcomes': {'win_banner': sum(r['win'] for r in rr), 'no_win_banner': sum(not r['win'] for r in rr)},
                         'sessions': sorted({r['session'] for r in rr}), 'kinds': {}, 'beats': []}
        for r in rr: prof['kinds'][r['kind']] = prof['kinds'].get(r['kind'], 0) + 1
        fps = [r.get('video_fps') for r in rr if r.get('video_fps')]
        prof['video_fps'] = dist(fps)
        for cue, beat, anchor, kind, src in BEATS:
            for branch in ('all', 'win', 'no-win'):
                sel = rr if branch == 'all' else [r for r in rr if r['win'] == (branch == 'win')]
                v = [x for x in (value(r, src, audio_feats(r)) for r in sel) if x is not None]
                if len(v) < 3: continue
                d = dist(v); dd.setdefault(beat, {})[branch] = d
                if branch != 'all':
                    a = dd[beat].get('all')
                    if a and abs(d['median'] - a['median']) < 120: continue  # only keep branches that differ
                row = {'cue': cue, 'beat': beat, 'branch': branch, 'anchor': anchor, 'kind': kind,
                       'observed': {k: d[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')},
                       'tolerance_ms': TOL_PHONE_VIDEO if (kind == 'video' and dev == 'portrait') else TOL[kind]}
                if beat in CONFIG: row['configured_ms'] = CONFIG[beat][dev]; row['configured_note'] = CONFIG[beat]['note']
                prof['beats'].append(row)
        aud = [audio_feats(r).get('dice_impacts') for r in rr]
        aud = [a for a in aud if a]
        if aud: prof['dice_impact_onsets_per_roll'] = dist(aud)
        D['devices'][dev] = dd
        C['profiles']['normal'][dev] = prof
    return D, C


def main(argv):
    A, OUT_D, OUT_C = argv[1:4]
    rows = [json.loads(l) for f in sorted(glob.glob(os.path.join(A, '*.jsonl'))) for l in open(f) if l.strip()]
    D, C = build(rows)
    json.dump(D, open(OUT_D, 'w'), indent=1)
    json.dump(C, open(OUT_C, 'w'), indent=1)
    print('rows', D['rows'], {d: C['profiles']['normal'][d]['rounds'] for d in C['profiles']['normal']})


if __name__ == '__main__':
    main(sys.argv)
