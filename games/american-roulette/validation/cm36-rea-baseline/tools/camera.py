"""CM-36 camera-move detection: per-frame mean absolute difference (MAD) over fixed regions that show
only static scenery in every camera pose (no wheel, HUD, chips or result tile), at 1/4 resolution.
A camera move is a run of frames whose motion energy exceeds a threshold set from the round's own
quiet frames. Usage: camera.py ROUND_DIR DEVICE (prints JSON per round)"""
import json
import sys

import numpy as np

from media import frames, frame_times

# regions as fractions (x0, y0, x1, y1) of the video frame; chosen from this campaign's stills
REGIONS = {
    'desktop': [(0.70, 0.17, 0.98, 0.70)],
    'portrait': [(0.62, 0.66, 0.98, 0.88)],
    'landscape': [(0.70, 0.17, 0.98, 0.70)],
    'small': [(0.70, 0.17, 0.98, 0.70)],
}


def energy(d, device):
    import os
    if os.path.exists(f'{d}/frames.json'):
        fr = json.load(open(f'{d}/frames.json'))
        ts = np.array([x['ts'] for x in fr]); src = f'{d}/screencast.mkv'
    else:
        # headful x11grab capture: wall-clock pts; the X frame lags the page's rAF stamp by 42 ms
        # (av_calib.py), so shift onto the page clock
        src = f'{d}/headful.mkv'; ts = frame_times(src) * 1000.0 - 42.0
    prev = None
    e = []
    for im in frames(src, gray=True):
        h, w = im.shape
        small = im[::4, ::4].astype(np.int16)
        hs, ws = small.shape
        if prev is None:
            e.append(0.0)
        else:
            v = 0.0
            for x0, y0, x1, y1 in REGIONS[device]:
                a = small[int(y0 * hs):int(y1 * hs), int(x0 * ws):int(x1 * ws)]
                b = prev[int(y0 * hs):int(y1 * hs), int(x0 * ws):int(x1 * ws)]
                v = max(v, float(np.abs(a - b).mean()))
            e.append(v)
        prev = small
    n = min(len(e), len(ts))
    return ts[:n], np.array(e[:n])


def moves(ts, e, t0, t1, thr):
    """Return [(start, end)] of runs where energy > thr inside [t0, t1]; gaps under 120 ms are joined
    (a dropped or duplicated screencast frame gives a zero difference)."""
    sel = (ts >= t0) & (ts <= t1)
    out = []
    cur = None
    for t, v in zip(ts[sel], e[sel]):
        if v > thr:
            if cur is None:
                cur = [t, t]
            elif t - cur[1] > 120:
                out.append(tuple(cur)); cur = [t, t]
            else:
                cur[1] = t
    if cur:
        out.append(tuple(cur))
    return [m for m in out if m[1] - m[0] > 150]


if __name__ == '__main__':
    d, device = sys.argv[1], sys.argv[2]
    ts, e = energy(d, device)
    np.save(f'{d}/camera-energy.npy', np.vstack([ts, e]))
    S = json.load(open(f'{d}/session.json'))
    spins = [i['t'] for i in S['inputs'] if i['label'] == 'spin']
    for k, sp in enumerate(spins):
        nxt = spins[k + 1] if k + 1 < len(spins) else ts[-1]
        sel = (ts > sp) & (ts < nxt)
        q = np.percentile(e[sel], 20) if sel.any() else 0
        thr = max(0.6, 4 * q)
        print(json.dumps({'round': k + 1, 'thr': round(thr, 2), 'moves': [(round(a - sp), round(b - sp)) for a, b in moves(ts, e, sp - 200, nxt, thr)]}))
