#!/usr/bin/env python3
"""aggregate.py RAW_DIR OUT_DIR -- per-round records, distributions and the frozen cadence bands.

Reads every timed session under RAW_DIR (desktop-*, portrait-*, small-*), runs analyse.py on each,
joins camera.py segments (CAMERA_JSONL) and audio.py onsets (AUDIO_JSONL) when given in the environment,
and writes OUT_DIR/rounds.jsonl, OUT_DIR/distributions.json and OUT_DIR/cadence-bands.json.
Standard library only (the camera and audio inputs are produced by the numpy/opencv tools).
"""
import json, os, statistics, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from analyse import analyse  # noqa: E402

raw, out = sys.argv[1], sys.argv[2]
FACTS = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'bundle-facts.json')))
TOL = {'dom': 50, 'ws': 50, 'video': 100, 'audio': 150}
SESS = sorted(d for d in os.listdir(raw) if d.split('-')[0] in ('desktop', 'portrait', 'small', 'landscape') and os.path.exists(os.path.join(raw, d, 'session.json')))


def load_jsonl(env):
    p = os.environ.get(env)
    res = {}
    if p and os.path.exists(p):
        for line in open(p):
            if line.strip():
                r = json.loads(line)
                res[(r['session'], r['round'])] = r
    return res


CAM = load_jsonl('CAMERA_JSONL')
AUD = load_jsonl('AUDIO_JSONL')


def dist(xs):
    xs = sorted(x for x in xs if x is not None)
    if not xs:
        return None
    q = lambda p: xs[min(len(xs) - 1, max(0, int(round(p * (len(xs) - 1)))))]
    return {'n': len(xs), 'min': round(xs[0], 1), 'p10': round(q(.1), 1), 'median': round(statistics.median(xs), 1),
            'p90': round(q(.9), 1), 'max': round(xs[-1], 1), 'mean': round(statistics.fmean(xs), 1),
            'sd': round(statistics.pstdev(xs), 1) if len(xs) > 1 else 0.0}


def fit(xs, ys):
    """least squares y = a + b x; returns intercept at 16.7 ms frames, slope, r2 (x = round's median frame ms).
    xs and ys are per round, in the same order: a round without a value carries None (never dropped)."""
    pts = [(x, y) for x, y in zip(xs, ys) if x is not None and y is not None]
    if len(pts) < 6:
        return None
    mx = statistics.fmean(p[0] for p in pts); my = statistics.fmean(p[1] for p in pts)
    sxx = sum((p[0] - mx) ** 2 for p in pts)
    if sxx < 1e-9:
        return None
    b = sum((p[0] - mx) * (p[1] - my) for p in pts) / sxx
    a = my - b * mx
    ss = sum((p[1] - my) ** 2 for p in pts) or 1e-9
    r2 = 1 - sum((p[1] - (a + b * p[0])) ** 2 for p in pts) / ss
    return {'at_16_7ms_frames': round(a + b * 16.7, 1), 'slope_ms_per_frame_ms': round(b, 2), 'r2': round(r2, 3), 'n': len(pts)}


def camera_moves(rec, cam):
    """label camera.py motion segments by the DOM phase windows of the round."""
    if not cam:
        return {}
    b = rec['beats']
    segs = cam['segments_start_end_dur_peak']
    res = {}
    def pick(name, lo, hi):
        # the longest motion segment that starts inside the phase window (short blips are HUD or wall-colour changes)
        cand = [s for s in segs if lo is not None and hi is not None and lo <= s[0] <= hi]
        if cand:
            s = max(cand, key=lambda x: x[2])
            res[name] = {'start': s[0], 'end': s[1], 'duration': s[2]}
    pick('draw', 0, (b['ball_1'] or 0) + 1500)
    pick('mega_multiplier', (b['ball_20'] or 0) + 1000, b['mega_counter_start'])
    pick('mega_ball', (b['mega_counter_start'] or 0) - 800, b['mega_ball_number_1'])
    pick('resolve', (b['mega_last_number'] or 0) + 300, (b['bets_reopen'] or 0))
    return res


rounds = []
unconfirmed = set()
for s in SESS:
    for r in analyse(os.path.join(raw, s)):
        if not r['speed_confirmed']:
            # the requested rate was never read back: its timings may be another rate's (MB-26)
            unconfirmed.add(s)
            continue
        r['camera'] = camera_moves(r, CAM.get((s, r['round'])))
        a = AUD.get((s, r['round']))
        if a:
            r['audio'] = {k: v for k, v in a.items() if k not in ('session', 'round', 'speed', 'onsets_ms_strength')}
            r['audio']['onsets'] = a['onsets_ms_strength']
        r['device_class'] = s.split('-')[0]
        r['music_muted'] = 'nomusic' in s
        rounds.append(r)

for s in sorted(unconfirmed):
    print('EXCLUDED', s, ': speed not confirmed')
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, 'rounds.jsonl'), 'w') as f:
    for r in rounds:
        rr = dict(r)
        if 'audio' in rr:
            rr['audio'] = {k: v for k, v in rr['audio'].items() if k != 'onsets'}
        if rr.get('outcome'):
            rr['outcome'] = {k: v for k, v in rr['outcome'].items()}
        f.write(json.dumps(rr) + '\n')


def rel(r, a, b):
    x, y = r['beats'].get(a), r['beats'].get(b)
    return None if x is None or y is None else y - x


def beat_rows(rs, speed):
    fr = [r['frame_ms']['p50'] if r.get('frame_ms') else None for r in rs]
    rows = []
    def add(cue, beat, anchor, kind, vals, configured=None, note=None, with_fit=True):
        d = dist(vals)
        if not d:
            return
        row = {'cue': cue, 'beat': beat, 'anchor': anchor, 'kind': kind, 'observed': d, 'tolerance_ms': TOL[kind]}
        if configured is not None:
            row['configured_ms'] = configured
        if with_fit:
            ft = fit(fr, vals)
            if ft:
                row['frame_rate_fit'] = ft
        if note:
            row['note'] = note
        rows.append(row)
    tt = FACTS['timing_table']; bd = FACTS['ball_draw_delays']
    add('Play', 'ws_start_sent', 'play', 'ws', [r['ws_start_sent'] for r in rs], note='StartGame sent after the PLAY press', with_fit=False)
    add('Play', 'ws_game_result', 'play', 'ws', [r['ws_game_result'] for r in rs], note='the whole round arrives in one GameResult', with_fit=False)
    add('Bets closed', 'panel_hidden', 'play', 'dom', [r['beats']['panel_hidden'] for r in rs])
    add('First ball', 'ball_1', 'play', 'dom', [r['beats']['ball_1'] for r in rs])
    pooled = [iv for r in rs for iv in (r.get('ball_intervals') or [])[1:15] if iv is not None]
    cfg = bd[f'{speed}_ms']
    add('Ball cadence', 'interval_balls_3_to_16', 'previous ball', 'dom', pooled, configured=cfg[2], note='DOM ball-list update to the next; pooled over balls 3..16', with_fit=False)
    for k in (17, 18, 19, 20):
        add('Ball cadence', f'interval_ball_{k}', f'ball_{k-1}', 'dom', [(r.get('ball_intervals') or [None] * 19)[k - 2] for r in rs], configured=cfg[k - 2])
    add('Last ball', 'ball_20', 'play', 'dom', [r['beats']['ball_20'] for r in rs])
    add('Mega Ball time', 'mega_header', 'play', 'dom', [r['beats']['mega_header'] for r in rs], note='the HUD ball list header turns to "Mega Ball" on the frame of ball 20')
    add('Mega multiplier lands', 'counter_start_after_last_ball', 'ball_20', 'dom', [rel(r, 'ball_20', 'mega_counter_start') for r in rs],
        configured=cfg[19] + tt['powerMultiplierPosition'][speed] + 3000 if speed != 'fast' else None,
        note='HUD multiplier counter starts; configured = last-ball delay + camera move + 3 s reel spin (the camera move and reel run concurrently in the code, so this is an upper bound)')
    add('Mega multiplier lands', 'counter_run', 'counter start', 'dom', [rel(r, 'mega_counter_start', 'mega_ball_number_1') for r in rs], note='HUD counts 1x..Nx, then shows the Mega Ball number')
    add('Mega Ball drawn', 'mega_number_after_last_ball', 'ball_20', 'dom', [rel(r, 'ball_20', 'mega_ball_number_1') for r in rs])
    add('Result', 'result_tile_in_after_mega_number', 'last mega number', 'dom', [rel(r, 'mega_last_number', 'result_tile_in') for r in rs])
    add('Second Mega Ball', 'second_counter_after_first_number', 'first mega number', 'dom', [rel(r, 'mega_ball_number_1', 'mega_counter_start_2') for r in rs], with_fit=False, note='double Mega Ball rounds only')
    add('Second Mega Ball', 'second_number_after_first_number', 'first mega number', 'dom', [rel(r, 'mega_ball_number_1', 'mega_ball_number_2') for r in rs], with_fit=False, note='double Mega Ball rounds only')
    add('Result', 'result_tile_fade_in', 'result tile in', 'dom', [rel(r, 'result_tile_in', 'result_tile_full') for r in rs])
    add('Credit', 'balance_settled_after_mega_number', 'mega number', 'dom', [rel(r, 'mega_last_number', 'balance_settled') if r['beats']['balance_settled'] else None for r in rs], note='wins only')
    add('Bets open', 'bets_reopen_after_result', 'result tile in', 'dom', [rel(r, 'result_tile_in', 'bets_reopen') for r in rs])
    add('Round', 'cycle_play_to_bets_open', 'play', 'dom', [r['beats']['bets_reopen'] for r in rs])
    for name, cfgv in (('draw', tt['ballDrawingPosition'][speed]), ('mega_multiplier', tt['powerMultiplierPosition'][speed]),
                       ('mega_ball', tt['powerBallPosition'][speed]), ('resolve', tt['gameResolvedPosition'][speed])):
        if speed == 'fast' and name in ('draw', 'mega_multiplier'):
            rows.append({'cue': 'Camera ' + name, 'beat': f'camera_{name}', 'anchor': 'n/a', 'kind': 'video', 'observed': None, 'tolerance_ms': TOL['video'],
                         'note': 'no camera move in Fast: the Fast betting pose is the drawing and multiplier pose (bundle createCameraFlow); motion seen in this window is ball and HUD motion, not the camera'})
            continue
        add('Camera ' + name, f'camera_{name}_start', 'play', 'video', [r['camera'].get(name, {}).get('start') for r in rs])
        add('Camera ' + name, f'camera_{name}_duration', 'move start', 'video', [r['camera'].get(name, {}).get('duration') for r in rs], configured=cfgv,
            note='motion-energy extent over the right-hand wall (eased tails fall under the threshold early)')
    return rows, fr


profiles = {}
dists = {}
for speed in ('normal', 'fast', 'slow'):
    for dev in ('desktop', 'portrait', 'small', 'landscape'):
        rs = [r for r in rounds if r['speed'] == speed and r['device_class'] == dev and r['beats']['ball_20'] is not None]
        if not rs:
            continue
        rows, fr = beat_rows(rs, speed)
        wins = sum(1 for r in rs if r.get('outcome') and (r['outcome']['win'] or 0) > 0)
        two = sum(1 for r in rs if r.get('outcome') and len(r['outcome']['mega_balls']) > 1)
        profiles.setdefault(speed, {})[dev] = {
            'label': FACTS['speed_modes']['labels'][speed], 'rounds': len(rs), 'sessions': sorted({r['session'] for r in rs}),
            'outcomes': {'win': wins, 'no_win': len(rs) - wins, 'two_mega_balls': two},
            'frame_ms_p50_per_round': dist(fr), 'beats': rows}
        dists[f'{speed}/{dev}'] = {r2['beat']: r2['observed'] for r2 in rows}

# audio cue clusters (music-muted desktop sessions): onsets that recur at the same offset from an anchor
def clusters(rs, anchor, lo, hi, min_frac=0.5, half=60):
    offs = []
    for r in rs:
        a = r['beats'].get(anchor) if anchor != 'play' else 0.0
        if a is None or 'audio' not in r:
            continue
        offs.append(sorted(o[0] - a for o in r['audio']['onsets'] if lo <= o[0] - a <= hi))
    n = len(offs)
    if n == 0:
        return n, []
    found = []
    grid = [lo + i * 10 for i in range(int((hi - lo) / 10) + 1)]
    taken = []
    scored = []
    for g in grid:
        hits = [min((abs(x - g), x) for x in o)[1] for o in offs if o and min(abs(x - g) for x in o) <= half]
        scored.append((len(hits), -statistics.pstdev(hits) if len(hits) > 1 else 0, g, hits))
    scored.sort(reverse=True)
    for cnt, _, g, hits in scored:
        if cnt < min_frac * n:
            break
        if any(abs(g - t) < 2 * half for t in taken):
            continue
        taken.append(g)
        found.append({'offset': dist(hits), 'rounds_with_onset': cnt, 'of_rounds': n})
    return n, sorted(found, key=lambda x: x['offset']['median'])

audio = {}
for speed in ('normal', 'fast', 'slow'):
    rs = [r for r in rounds if r['speed'] == speed and r['device_class'] == 'desktop' and r['music_muted'] and 'audio' in r and r['beats']['ball_20']]
    if not rs:
        continue
    A = {}
    for anchor, lo, hi in (('play', -300, 1500), ('ball_20', -500, 9000), ('mega_counter_start', -2500, 3000),
                           ('mega_ball_number_1', -2500, 2500), ('result_tile_in', -1500, 3500)):
        n, cl = clusters(rs, anchor, lo, hi)
        A[anchor] = {'rounds': n, 'recurring_onsets': cl}
    # ball ticks: best constant shift between the 20 DOM ball updates and the onsets
    shifts = []
    for r in rs:
        dom = [r['beats'][f'ball_{k}'] for k in range(1, 21) if r['beats'][f'ball_{k}'] is not None]
        on = [o[0] for o in r['audio']['onsets']]
        best = None
        for sft in range(-800, 801, 5):
            c = sum(1 for t in dom if any(abs(o - (t + sft)) <= 30 for o in on))
            if best is None or c > best[0]:
                best = (c, sft)
        shifts.append((best[1], best[0]))
    A['ball_tick_vs_dom_ball'] = {'shift_ms': dist([s for s, c in shifts]), 'matched_of_20': dist([c for s, c in shifts]),
                                  'note': 'constant shift that best aligns onsets with the 20 DOM ball-list updates (negative = sound before the HUD update)'}
    audio[speed] = A

# fingerprinted cues: a sample played alone gives the same spectral-flux peak every time, so onsets are named
# by their peak strength (classes read off the music-muted captures, see README) and timed against DOM beats
FP = {'play_press': (1490, 1500), 'ball_tick': (660, 720), 'final_ball_shown': (1000, 1210), 'wheel_launch': (430, 440),
      'win_small_stinger': (894, 900), 'no_win_stinger': (868, 874), 'line_hit_triple_first': (329, 335)}
def fp_rows(rs):
    res = {}
    for name, (lo, hi) in FP.items():
        lags = []
        for r in rs:
            b = r['beats']; on = [o[0] for o in r['audio']['onsets'] if lo <= o[1] <= hi]
            if name == 'play_press':
                lags += [o for o in on if -200 <= o <= 1500][:1]
            elif name == 'ball_tick':
                # only balls whose neighbours are at least 700 ms away, so each tick pairs unambiguously
                # (Normal balls 17..20, every Relax ball, no Fast ball)
                for k in range(2, 21):
                    t, tp, tn = b.get(f'ball_{k}'), b.get(f'ball_{k-1}'), b.get(f'ball_{k+1}') if k < 20 else None
                    if t is None or tp is None or t - tp < 700 or (tn is not None and tn - t < 700):
                        continue
                    c = [o - t for o in on if -300 <= o - t <= 900]
                    if c:
                        lags.append(c[0])
            elif name == 'final_ball_shown':
                for key in ('mega_ball_number_1', 'mega_ball_number_2'):
                    t = b.get(key)
                    c = [o - t for o in on if t is not None and -1500 <= o - t <= 500]
                    if c:
                        lags.append(c[0])
            elif name == 'wheel_launch':
                t = b.get('ball_20')
                c = [o - t for o in on if t is not None and 0 <= o - t <= 6000]
                if c:
                    lags.append(c[0])
            else:
                t = b.get('result_tile_in')
                c = [o - t for o in on if t is not None and -2500 <= o - t <= 2500]
                if c:
                    lags.append(c[0])
        anchor = {'play_press': 'play', 'ball_tick': 'DOM ball-list update of the same ball', 'final_ball_shown': 'DOM Mega Ball number',
                  'wheel_launch': 'ball_20 (DOM)', 'win_small_stinger': 'result_tile_in', 'no_win_stinger': 'result_tile_in',
                  'line_hit_triple_first': 'result_tile_in'}[name]
        d = dist(lags)
        if d:
            res[name] = {'flux_peak_class': [lo, hi], 'anchor': anchor, 'kind': 'audio', 'lag_ms': d, 'tolerance_ms': TOL['audio']}
    return res
for speed in list(audio):
    rs = [r for r in rounds if r['speed'] == speed and r['device_class'] == 'desktop' and r['music_muted'] and 'audio' in r and r['beats']['ball_20']]
    audio[speed]['fingerprinted_cues'] = fp_rows(rs)

json.dump({'schema_version': 1, 'profiles': dists}, open(os.path.join(out, 'distributions.json'), 'w'), indent=1)
cad = {
    'schema_version': 1,
    'campaign': 'games-mega-ball-rea (2026-10-21)',
    'reference': 'Evolution First Person Mega Ball public demo, game bundle rngmegabal.46724750.js',
    'clock': 'ms; anchor play = the PLAY press (companion input log); DOM beats from the read-only observer (page epoch clock); video from screencast compositor timestamps; audio from FFmpeg pulse packet wall clock (no latency correction)',
    'tolerance_ms': TOL,
    'check': 'a timing test passes when an EDGE beat falls inside [min - tol, max + tol] of its row; rows with frame_rate_fit also give the value extrapolated to 60 fps rendering, which EDGE should target',
    'load_caveat': 'the workstation was heavily loaded during capture (load 60-85 on 20 cores); the reference renders its scene timers per frame, so beats stretch with the frame interval; frame_ms_p50_per_round records it and frame_rate_fit removes it',
    'profiles': profiles,
    'audio_cues_desktop_music_muted': audio,
}
json.dump(cad, open(os.path.join(out, 'cadence-bands.json'), 'w'), indent=1)
print('rounds', len(rounds), 'profiles', {k: {d: v['rounds'] for d, v in p.items()} for k, p in profiles.items()})
