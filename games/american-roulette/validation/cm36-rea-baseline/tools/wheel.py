"""CM-36 wheel motion measurement from the 60 fps screencast.

Per frame inside each round's stationary-camera window it measures:
  - the rotor angle, from the two green pockets (0 and 00, 180 degrees apart) and their green number
    labels, with the doubled-angle mean (one angle modulo 180 degrees), then unwrapped;
  - the ball, a small round saturated-white blob that is not static, in ellipse-normalised polar
    coordinates (rho = 1 on the green-label ring).
Angles are image-plane angles after mapping the wheel's projected ellipse to a circle; the camera
holds still for the whole window, so the perspective error is periodic and cancels over a revolution.
One decode pass per session. Usage: wheel.py DEVICE SESSION_DIR [analysis.jsonl] (prints JSON lines)
"""
import json
import math
import sys

import cv2
import numpy as np

from media import frames

# wheel regions (x0, y0, x1, y1) in native screencast pixels, from this campaign's stills
ROI = {
    'portrait': (0, 350, 780, 1010),    # 780x1688 frames, top-down wheel (both wrapper-bar variants)
    'desktop': (60, 400, 610, 760),     # 1440x900 frames, 3/4 overview at left (teal star band excluded)
}


def green_blobs(hsv):
    m = ((hsv[..., 0] > 70) & (hsv[..., 0] < 100) & (hsv[..., 1] > 120) & (hsv[..., 2] > 60)).astype(np.uint8)
    n, _, st, cen = cv2.connectedComponentsWithStats(m)
    return [(cen[k][0], cen[k][1], int(st[k, 4])) for k in range(1, n) if 25 < st[k, 4] < 1500]


def white_blobs(hsv):
    m = ((hsv[..., 2] > 225) & (hsv[..., 1] < 60)).astype(np.uint8)
    n, _, st, cen = cv2.connectedComponentsWithStats(m)
    out = []
    for k in range(1, n):
        a = st[k, 4]; w = st[k, 2]; h = st[k, 3]
        if 5 <= a <= 400 and 0.5 < w / max(h, 1) < 2.0 and a / (w * h) > 0.5:
            out.append((cen[k][0], cen[k][1], int(a)))
    return out


def to_polar(x, y, e):
    (cx, cy), (w, h), ang = e
    t = math.radians(ang)
    dx, dy = x - cx, y - cy
    u = (dx * math.cos(t) + dy * math.sin(t)) / (w / 2)
    v = (-dx * math.sin(t) + dy * math.cos(t)) / (h / 2)
    return math.hypot(u, v), (math.degrees(math.atan2(v, u)) + ang) % 360


def fit_rings(pts):
    """Fit all green points, then refit only the outer (number-label) ring."""
    P = np.array([(x, y) for x, y, _ in pts], np.float32)
    e = cv2.fitEllipse(P)
    for _ in range(2):
        r = np.array([to_polar(x, y, e)[0] for x, y in P])
        outer = P[r > np.median(r)]
        if len(outer) < 20:
            break
        e = cv2.fitEllipse(outer)
    return e


def collect(d, device, windows):
    """windows: list of (t_from, t_to) epoch ms. Returns per window the raw blob records."""
    fr = json.load(open(f'{d}/frames.json'))
    ts = np.array([x['ts'] for x in fr])
    x0, y0, x1, y1 = ROI[device]
    recs = [[] for _ in windows]
    lo = min(w[0] for w in windows); hi = max(w[1] for w in windows)
    gen = frames(f'{d}/screencast.mkv', gray=False)
    for i, im in enumerate(gen):
        if i >= len(ts):
            break
        t = ts[i]
        if t < lo:
            continue
        if t > hi:
            break
        hit = [k for k, (a, b) in enumerate(windows) if a <= t <= b]
        if not hit:
            continue
        hsv = cv2.cvtColor(im[y0:y1, x0:x1], cv2.COLOR_RGB2HSV)
        g = [(x + x0, y + y0, a) for x, y, a in green_blobs(hsv)]
        w = [(x + x0, y + y0, a) for x, y, a in white_blobs(hsv)]
        for k in hit:
            recs[k].append((t, g, w))
    gen.close()
    return recs


def measure(recs):
    allg = [p for r in recs for p in r[1]]
    if len(allg) < 30:
        return None
    e = fit_rings(allg)
    static = {}
    for _, _, w in recs:
        for x, y, a in w:
            key = (int(x // 4), int(y // 4))
            static[key] = static.get(key, 0) + 1
    thr = 0.25 * len(recs)
    rot_t, rot_a = [], []
    prev = None; acc = 0.0
    ball = []
    for t, g, w in recs:
        z = 0j
        for x, y, a in g:
            rho, th = to_polar(x, y, e)
            if 0.6 < rho < 1.25:
                z += a * complex(math.cos(math.radians(2 * th)), math.sin(math.radians(2 * th)))
        if abs(z) > 0:
            a2 = (math.degrees(math.atan2(z.imag, z.real)) / 2) % 180
            if prev is not None:
                acc += (a2 - prev + 90) % 180 - 90
            prev = a2
            rot_t.append(t); rot_a.append(acc)
        c = []
        for x, y, a in w:
            if static.get((int(x // 4), int(y // 4)), 0) > thr:
                continue
            rho, th = to_polar(x, y, e)
            if 0.55 < rho < 1.6:
                c.append((rho, th, a, x, y))
        ball.append((t, c))
    return e, np.array(rot_t), np.array(rot_a), ball


def track_ball(ball):
    """Follow one ball through candidate blobs; returns arrays t, rho, unwrapped theta (deg)."""
    T, R, A = [], [], []
    last = None
    for t, c in ball:
        if not c:
            continue
        if last is None:
            best = max(c, key=lambda q: q[0])   # start on the track: the outermost candidate
            if best[0] < 1.2:
                continue
            ang = best[1]
        else:
            lt, lr, la = last
            dt = (t - lt) / 1000.0
            if dt > 0.6:
                last = None
                continue
            def cost(q):
                dth = (q[1] - la % 360 + 180) % 360 - 180
                return abs(q[0] - lr) * 300 + abs(dth)
            best = min(c, key=cost)
            dth = (best[1] - la % 360 + 180) % 360 - 180
            if abs(dth) > 60 or abs(best[0] - lr) > 0.35:
                continue
            ang = la + dth
        T.append(t); R.append(best[0]); A.append(ang)
        last = (t, best[0], ang)
    return np.array(T), np.array(R), np.array(A)


def rate(t, a, t0, t1):
    s = (t >= t0) & (t <= t1)
    if s.sum() < 4:
        return None
    return float(np.polyfit((t[s] - t[s][0]) / 1000.0, a[s], 1)[0])


def events(e, rt, ra, ball, t0):
    out = {'ellipse': [[round(v, 1) for v in e[0]], [round(v, 1) for v in e[1]], round(e[2], 1)]}
    if len(rt) > 30:
        bins = []
        tb = rt[0]
        while tb + 1000 <= rt[-1]:
            w = rate(rt, ra, tb, tb + 1000)
            if w is not None:
                bins.append((tb + 500 - t0, w))
            tb += 1000
        out['rotor_w_bins'] = [(round(a), round(b, 2)) for a, b in bins]
        out['rotor_w_mean'] = round(abs(rate(rt, ra, rt[0], rt[-1])), 2)
        ws = np.array([b for _, b in bins]); tt = np.array([a for a, _ in bins]) / 1000.0
        if len(ws) >= 3 and (np.sign(ws) == np.sign(ws[0])).all():
            k = np.polyfit(tt, np.log(np.abs(ws)), 1)
            out['rotor_decay_per_s'] = round(float(-k[0]), 4)
        out['rotor_dir'] = int(np.sign(ra[-1] - ra[0]))
    T, R, A = track_ball(ball)
    out['ball_detections'] = int(len(T))
    if len(T) < 20:
        return out
    track_rho = float(np.median(R[:min(30, len(R))]))
    out['ball_first_seen'] = round(T[0] - t0, 1)
    out['ball_track_rho'] = round(track_rho, 3)
    out['ball_dir'] = int(np.sign(A[min(len(A) - 1, 20)] - A[0]))
    out['ball_w_first'] = round(abs(rate(T, A, T[0], T[0] + 400) or 0), 1)
    leave = None
    for i in range(len(R) - 3):
        if (R[i:i + 3] < track_rho - 0.08).all():
            leave = i; break
    if leave is None:
        return out
    tl = T[leave]
    out['ball_leave_track'] = round(tl - t0, 1)
    out['ball_w_at_leave'] = round(abs(rate(T, A, tl - 400, tl) or 0), 1)
    out['ball_revs_on_track_seen'] = round(abs(A[leave] - A[0]) / 360.0, 2)
    if len(rt) < 10:
        return out
    rot = np.interp(T, rt, ra)
    rel = A - rot
    settle = None
    for i in range(leave, len(T)):
        j = int(np.searchsorted(T, T[i] + 400))
        if j >= len(T):
            break
        if T[j] - T[i] < 700 and abs((rel[j] - rel[i]) / ((T[j] - T[i]) / 1000.0)) < 25 and R[i:j].max() < 1.05:
            settle = i; break
    if settle is None:
        return out
    out['ball_settled'] = round(T[settle] - t0, 1)
    seg = R[leave:settle + 1]
    k = 0; lo = seg[0]; rising = False
    for v in seg[1:]:
        if v < lo and not rising:
            lo = v
        elif not rising and v - lo > 0.03:
            k += 1; rising = True; hi = v
        elif rising:
            if v > hi:
                hi = v
            elif hi - v > 0.03:
                rising = False; lo = v
    out['ball_radial_rebounds'] = k
    out['ball_descent_ms'] = round(T[settle] - tl, 1)
    out['ball_rel_rotor_deg_in_descent'] = round(float(abs(rel[settle] - rel[leave])), 1)
    return out


def cache_session(device, d, rows):
    """Decode once and keep the per-frame blobs so event logic can be re-run cheaply."""
    S = json.load(open(f'{d}/session.json'))
    spins = [i['t'] for i in S['inputs'] if i['label'] == 'spin']
    wins = []
    for k, sp in enumerate(spins):
        row = next((r for r in rows if r['session'] == d.split('/')[-1] and r['round'] == k + 1), None)
        if row and row['beats'].get('cam_to_wheel_end') and row['beats'].get('result_banner'):
            a = sp + row['beats']['cam_to_wheel_end'] + 50
            b = sp + (row['beats'].get('cam_to_grid_start') or row['beats']['result_banner'] + 3000) - 50
        else:
            a, b = sp + 3000, sp + 16500
        wins.append((a, b))
    recs = collect(d, device, wins)
    out = []
    for k, (sp, r) in enumerate(zip(spins, recs)):
        out.append({'session': d.split('/')[-1], 'round': k + 1, 't0': sp, 'window': [wins[k][0] - sp, wins[k][1] - sp], 'recs': r})
    json.dump(out, open(f'{d}/wheel-blobs.json', 'w'))
    return out


if __name__ == '__main__':
    device, d = sys.argv[1], sys.argv[2].rstrip('/')
    rows = [json.loads(l) for l in open(sys.argv[3])] if len(sys.argv) > 3 else []
    cache_session(device, d, rows)
