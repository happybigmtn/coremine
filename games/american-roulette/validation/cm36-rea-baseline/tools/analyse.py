"""CM-36 per-round beat extraction. Usage: analyse.py DEVICE SESSION_DIR... > rounds.jsonl
Every time is in ms from the SPIN input of that round (the commit). DOM beats come from the read-only
observer (page clock); video beats from the screencast's own compositor timestamps (same epoch clock).
"""
import json
import sys

import numpy as np

import camera

DEV = sys.argv[1]


def opv(v):
    return None if v is None else float(v.split('@')[0])


def first(log, key, t0, t1, pred):
    for t, k, v in log:
        if k == key and t0 <= t <= t1 and pred(v):
            return t
    return None


def series(log, key, t0, t1):
    return [(t, v) for t, k, v in log if k == key and t0 <= t <= t1]


def fade(log, key, t0, t1):
    """(in_start, in_end, out_start, out_end) from effective-opacity samples of one element."""
    s = [(t, opv(v)) for t, v in series(log, key, t0, t1)]
    ins = next((t for t, o in s if o and o > 0), None)
    ine = next((t for t, o in s if ins and t >= ins and o is not None and o >= 1.0), None)
    outs = next((t for t, o in s if ine and t > ine and (o is None or o < 1.0)), None)
    oute = next((t for t, o in s if outs and t >= outs and (o is None or o <= 0.0)), None)
    return ins, ine, outs, oute


def rel(x, t0):
    return None if x is None else round(x - t0, 1)


def analyse_session(d):
    S = json.load(open(f'{d}/session.json'))
    log = S['obsLog']
    spins = [i for i in S['inputs'] if i['label'] == 'spin']
    rounds_meta = S['rounds']
    import os
    cache = f'{d}/camera-energy.npy'
    try:
        if os.path.exists(cache):
            ts, e = np.load(cache)
        else:
            ts, e = camera.energy(d, DEV if DEV in camera.REGIONS else 'desktop')
            np.save(cache, np.vstack([ts, e]))
    except Exception:  # noqa: BLE001
        ts, e = None, None
    out = []
    for k, sp in enumerate(spins):
        t0 = sp['t']
        t1 = spins[k + 1]['t'] - 50 if k + 1 < len(spins) else t0 + 60000
        meta = next((r for r in rounds_meta if r.get('spin') == t0), {})
        if meta.get('error'):
            continue
        r = {'session': d.split('/')[-1], 'device': DEV, 'speed': S['speed'], 'round': k + 1,
             'book': meta.get('book'), 'result': meta.get('recent'), 'banner': meta.get('win')}
        banner = first(log, 'win', t0, t1, lambda v: v is not None)
        if banner is None:
            continue
        r['outcome'] = 'win' if 'YOU WIN' in (meta.get('win') or '') else 'loss'
        gone = first(log, 'win', banner, t1, lambda v: v is None)
        b = {}
        b['result_banner'] = banner
        b['result_number_strip'] = first(log, 'recent', t0 + 500, t1, lambda v: True)
        b['credit'] = first(log, 'balance', t0 + 500, banner + 1500, lambda v: True) if r['outcome'] == 'win' else None
        b['total_bet_cleared'] = first(log, 'total', t0 + 500, banner + 1500, lambda v: True)
        b['last_win_title'] = first(log, 'totalTitle', t0 + 500, banner + 1500, lambda v: v and 'LAST' in v.upper())
        ti = fade(log, 'op:winning-number-container', banner - 50, (gone or t1) + 100)
        b['tile_in_start'], b['tile_in_end'], b['tile_out_start'], b['tile_out_end'] = ti
        wi = fade(log, 'op:winning-message-content-container', banner - 50, (gone or t1) + 100) if r['outcome'] == 'win' else (None,) * 4
        b['win_amount_in_start'], b['win_amount_in_end'] = wi[0], wi[1]
        rb = fade(log, 'op:rebet-repeat', banner - 50, t1)
        b['rebet_in_start'], b['rebet_in_end'], b['rebet_out_start'], b['rebet_out_end'] = rb
        b['banner_gone'] = gone
        b['spin_tooltip'] = first(log, 'tooltip', (gone or banner) - 3000, t1, lambda v: bool(v))
        # camera moves (video)
        if ts is not None:
            sel = (ts > t0) & (ts < t1)
            q = np.percentile(e[sel], 20) if sel.any() else 0
            thr = max(0.6, 4 * q)
            mv = camera.moves(ts, e, t0 - 200, t1, thr)
            mv = [refine(ts, e, a, z) for a, z in mv]
            merged = []
            for a, z in mv:   # refined edges of one eased move can split it in two; rejoin touching runs
                if merged and a - merged[-1][1] <= 60:
                    merged[-1] = (merged[-1][0], max(z, merged[-1][1]))
                else:
                    merged.append((a, z))
            mv = merged
            r['camera_moves'] = [(rel(a, t0), rel(z, t0)) for a, z in mv]
            if mv:
                b['cam_to_wheel_start'], b['cam_to_wheel_end'] = mv[0]
                back = [m for m in mv[1:] if m[0] > banner]
                if back:
                    b['cam_to_grid_start'], b['cam_to_grid_end'] = back[0]
        r['beats'] = {k2: rel(v, t0) for k2, v in b.items()}
        r['t0'] = t0
        out.append(r)
    return out


def refine(ts, e, a, z):
    """Widen a thresholded move to where its energy falls under 3% of the move's own peak."""
    i0 = int(np.searchsorted(ts, a)); i1 = int(np.searchsorted(ts, z))
    pk = e[i0:i1 + 1].max() if i1 >= i0 else 0
    lo = 0.03 * pk
    while i0 > 0 and e[i0 - 1] > lo and ts[i0] - ts[i0 - 1] < 120:
        i0 -= 1
    while i1 + 1 < len(e) and e[i1 + 1] > lo and ts[i1 + 1] - ts[i1] < 120:
        i1 += 1
    # the first frame with energy is the first frame that differs, so the move began one frame earlier
    return ts[max(i0 - 1, 0)], ts[i1]


if __name__ == '__main__':
    for d in sys.argv[2:]:
        for r in analyse_session(d.rstrip('/')):
            print(json.dumps(r))
