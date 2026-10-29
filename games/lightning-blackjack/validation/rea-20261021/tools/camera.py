"""games-local LBJ camera-move detection (after CM-36's camera.py): per-frame mean absolute difference
(MAD) over regions that show only static scenery (room pillars and the table rail at the frame's sides;
no cards, chips, HUD or plaques) at 1/4 resolution, divided by the frame interval so that dropped
screencast frames do not read as motion. A camera move is a run of frames whose motion rate exceeds a
threshold set from the session's own quiet frames.
Usage: camera.py SESSION_DIR [DEVICE]  -> writes camera-energy.npy, prints one JSON line per round with
the moves relative to CLIENT_PRESSED_DEAL and to the Resolved message."""
import json
import os
import sys

import cv2
import numpy as np

REGIONS = {
    # (x0, y0, x1, y1) fractions of the video frame, chosen from this campaign's stills (sheet2)
    'desktop': [(0.00, 0.08, 0.10, 0.62), (0.90, 0.08, 1.00, 0.62)],
}


def energy(d, device='desktop'):
    cache = f'{d}/camera-energy.npy'
    if os.path.exists(cache):
        a = np.load(cache)
        return a[0], a[1]
    fr = json.load(open(f'{d}/frames.json'))
    ts = np.array([x['ts'] for x in fr])
    cap = cv2.VideoCapture(f'{d}/screencast.mkv')
    prev = None; e = []
    while True:
        ok, im = cap.read()
        if not ok:
            break
        g = cv2.cvtColor(im, cv2.COLOR_BGR2GRAY)[::4, ::4].astype(np.int16)
        if prev is None:
            e.append(0.0)
        else:
            hs, ws = g.shape; v = 0.0
            for x0, y0, x1, y1 in REGIONS[device]:
                a = g[int(y0 * hs):int(y1 * hs), int(x0 * ws):int(x1 * ws)]
                b = prev[int(y0 * hs):int(y1 * hs), int(x0 * ws):int(x1 * ws)]
                v = max(v, float(np.abs(a - b).mean()))
            e.append(v)
        prev = g
    n = min(len(e), len(ts))
    ts, e = ts[:n], np.array(e[:n])
    dt = np.diff(ts, prepend=ts[0] - 16.7)
    rate = e / np.clip(dt, 8, 500) * 16.7  # MAD per 60 Hz frame
    np.save(cache, np.vstack([ts, rate]))
    return ts, rate


def moves(ts, e, t0, t1, thr, join=250, minlen=200):
    sel = (ts >= t0) & (ts <= t1)
    out = []; cur = None
    for t, v in zip(ts[sel], e[sel]):
        if v > thr:
            if cur is None:
                cur = [t, t]
            elif t - cur[1] > join:
                out.append(tuple(cur)); cur = [t, t]
            else:
                cur[1] = t
    if cur:
        out.append(tuple(cur))
    return [m for m in out if m[1] - m[0] >= minlen]


if __name__ == '__main__':
    d = sys.argv[1]; device = sys.argv[2] if len(sys.argv) > 2 else 'desktop'
    ts, e = energy(d, device)
    S = json.load(open(f'{d}/session.json'))
    ws = S['ws']
    deals = [w['t'] for w in ws if w['dir'] == 'out' and w['type'] == 'CLIENT_PRESSED_DEAL']
    q = np.percentile(e, 30); thr = max(0.35, 5 * q)
    for k, t0 in enumerate(deals):
        nxt = deals[k + 1] if k + 1 < len(deals) else ts[-1]
        res = next((w['t'] for w in ws if w['dir'] == 'in' and w['type'] == 'Resolved' and t0 < w['t'] < nxt), None)
        mv = moves(ts, e, t0 - 300, nxt - 300, thr)
        sel = (ts >= t0) & (ts < nxt)
        dts = np.diff(ts[sel])
        print(json.dumps({'round': k + 1, 'thr': round(float(thr), 2), 'frame_dt_p50': round(float(np.median(dts)), 1) if len(dts) else None,
                          'moves_from_deal': [(round(a - t0), round(b - t0)) for a, b in mv],
                          'resolved_ms': round(res - t0) if res else None,
                          'moves_from_resolved': [(round(a - res), round(b - res)) for a, b in mv if res and a > res - 300] if res else None}))
