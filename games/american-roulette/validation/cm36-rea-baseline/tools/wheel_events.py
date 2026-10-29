"""CM-36 wheel events from cached blobs (wheel.py output). Usage:
  wheel_events.py DEVICE SESSION_DIR... > wheel-DEVICE.jsonl
Two passes per device and wrapper variant:
  1. per round, fit the green-label ellipse and follow the ball through white blobs;
  2. pool the ball's on-track positions of every round to fit the ball-track ellipse (the camera
     pose is identical for every spin of one device and layout variant), then express the ball in
     that ellipse's polar coordinates (rho_track = 1 on the track) and extract the events.
Rotor speed: unwrapped green-pocket angle over whole revolutions (periodic projection error cancels).
"""
import json
import math
import sys

import cv2
import numpy as np

from wheel import fit_rings, to_polar

LAUNCH_S = 0.65   # ball launch from the audio roll onset (audio.py), commit-relative seconds


def ball_track(recs, e, static_thr=0.25):
    static = {}
    for _, _, w in recs:
        for x, y, a in w:
            key = (int(x // 4), int(y // 4)); static[key] = static.get(key, 0) + 1
    thr = static_thr * len(recs)
    T, X, Y = [], [], []
    last = None
    for t, _, w in recs:
        c = []
        for x, y, a in w:
            if static.get((int(x // 4), int(y // 4)), 0) > thr:
                continue
            rho, th = to_polar(x, y, e)
            if 0.55 < rho < 1.65:
                c.append((rho, th, x, y))
        if not c:
            continue
        if last is None:
            best = max(c, key=lambda q: q[0])
            if best[0] < 1.25:
                continue
        else:
            lt, lr, lth = last
            if t - lt > 600:
                last = None
                continue
            best = min(c, key=lambda q: abs(q[0] - lr) * 300 + abs((q[1] - lth + 180) % 360 - 180))
            if abs((best[1] - lth + 180) % 360 - 180) > 60 or abs(best[0] - lr) > 0.35:
                continue
        T.append(t); X.append(best[2]); Y.append(best[3])
        last = (t, best[0], best[1])
    return np.array(T), np.array(X), np.array(Y)


def rotor_series(recs, e):
    rt, ra = [], []
    prev = None; acc = 0.0
    for t, g, _ in recs:
        z = 0j
        for x, y, a in g:
            rho, th = to_polar(x, y, e)
            if 0.6 < rho < 1.25:
                z += a * complex(math.cos(math.radians(2 * th)), math.sin(math.radians(2 * th)))
        if abs(z) == 0:
            continue
        a2 = (math.degrees(math.atan2(z.imag, z.real)) / 2) % 180
        if prev is not None:
            acc += (a2 - prev + 90) % 180 - 90
        prev = a2
        rt.append(t); ra.append(acc)
    return np.array(rt), np.array(ra)


def fit_track_ellipse(points):
    P = np.array(points, np.float32)
    e = cv2.fitEllipse(P)
    for _ in range(3):
        r = np.array([to_polar(x, y, e)[0] for x, y in P])
        keep = np.abs(r - 1) < 0.03
        if keep.sum() < 50:
            break
        e = cv2.fitEllipse(P[keep])
    return e


def unwrap(th, T=None):
    """Unwrap angles; across detection gaps longer than 80 ms, choose the branch closest to the
    angle predicted from the angular velocity of the preceding 300 ms (the ball turns more than
    180 degrees during a long occlusion behind the turret)."""
    out = [th[0]]
    for i in range(1, len(th)):
        d = (th[i] - out[-1] + 180) % 360 - 180
        if T is not None and T[i] - T[i - 1] > 80 and i >= 3:
            j = i - 1
            while j > 0 and T[i - 1] - T[j - 1] <= 300:
                j -= 1
            if T[i - 1] - T[j] > 50:
                w = (out[i - 1] - out[j]) / (T[i - 1] - T[j])
                pred = w * (T[i] - T[i - 1])
                d += 360 * round((pred - d) / 360)
        out.append(out[-1] + d)
    return np.array(out)


def slope(t, a):
    if len(t) < 4:
        return None
    return float(np.polyfit((t - t[0]) / 1000.0, a, 1)[0])


def round_events(r, te, le, T, X, Y, rt, ra):
    t0 = r['t0']
    out = {'session': r['session'], 'round': r['round'], 'window': [round(v) for v in r['window']]}
    if len(rt) > 30:
        # whole revolutions only
        span = ra[-1] - ra[0]
        n = int(abs(span) // 360)
        if n >= 1:
            target = ra[0] + math.copysign(360 * n, span)
            i = int(np.argmin(np.abs(ra - target)))
            out['rotor_w'] = round(abs((ra[i] - ra[0]) / ((rt[i] - rt[0]) / 1000.0)), 2)
            out['rotor_revs_used'] = n
            if n >= 2:
                # first and last whole revolution: decay estimate
                i1 = int(np.argmin(np.abs(ra - (ra[0] + math.copysign(360, span)))))
                j0 = int(np.argmin(np.abs(ra - (ra[i] - math.copysign(360, span)))))
                w1 = abs(360 / ((rt[i1] - rt[0]) / 1000.0)); w2 = abs(360 / ((rt[i] - rt[j0]) / 1000.0))
                dt = ((rt[i] + rt[j0]) - (rt[i1] + rt[0])) / 2000.0
                out['rotor_w_first_rev'] = round(w1, 2); out['rotor_w_last_rev'] = round(w2, 2)
                out['rotor_decay_per_s'] = round(math.log(w1 / w2) / dt, 4) if dt > 0 else None
        else:
            out['rotor_w'] = round(abs(slope(rt, ra) or 0), 2)
            out['rotor_revs_used'] = round(abs(span) / 360, 2)
        out['rotor_dir'] = int(np.sign(ra[-1] - ra[0]))
    if len(T) < 15:
        out['ball_detections'] = int(len(T))
        return out
    pol = [to_polar(x, y, te) for x, y in zip(X, Y)]
    R = np.array([p[0] for p in pol]); A = unwrap(np.array([p[1] for p in pol]), T)
    out['ball_detections'] = int(len(T))
    out['ball_first_seen'] = round(T[0] - t0, 1)
    out['ball_dir'] = int(np.sign(A[min(len(A) - 1, 15)] - A[0]))
    s = T <= T[0] + 400
    out['ball_w_first'] = round(abs(slope(T[s], A[s]) or 0), 1)
    leave = None
    for i in range(len(R) - 4):
        if (R[i:i + 4] < 0.94).all():
            leave = i; break
    if leave is None:
        return out
    tl = T[leave]
    out['ball_leave_track'] = round(tl - t0, 1)
    s = (T >= tl - 500) & (T < tl)
    out['ball_w_at_leave'] = round(abs(slope(T[s], A[s]) or 0), 1)
    out['ball_revs_on_track_seen'] = round(abs(A[leave] - A[0]) / 360.0, 2)
    # on-track decay of the ball's angular velocity (0.5 s bins)
    bins = []
    tb = T[0]
    while tb + 500 <= tl:
        s = (T >= tb) & (T < tb + 500)
        w = slope(T[s], A[s])
        if w is not None:
            bins.append(((tb + 250 - t0) / 1000.0, abs(w)))
        tb += 500
    if len(bins) >= 3:
        bt = np.array([b[0] for b in bins]); bw = np.array([b[1] for b in bins])
        k = np.polyfit(bt, np.log(bw), 1)
        out['ball_track_decay_per_s'] = round(float(-k[0]), 4)
        out['ball_w_bins'] = [(round(a, 2), round(b, 1)) for a, b in bins]
        # model-assisted: angular travel between a launch at LAUNCH_S and the first sighting, from the fit
        w0 = math.exp(k[1]); kk = -k[0]; ts0 = (T[0] - t0) / 1000.0
        if kk > 0:
            pre = w0 / kk * (math.exp(-kk * LAUNCH_S) - math.exp(-kk * ts0))
        else:
            pre = w0 * (ts0 - LAUNCH_S)
        out['ball_w_fit_at_launch'] = round(float(w0 * math.exp(-kk * LAUNCH_S)), 1)
        out['ball_revs_on_track_from_launch_est'] = round(out['ball_revs_on_track_seen'] + pre / 360.0, 2)
    if len(rt) < 10:
        return out
    rot = np.interp(T, rt, ra)
    rel = A - rot
    settle = None
    for i in range(leave, len(T)):
        j = int(np.searchsorted(T, T[i] + 400))
        if j >= len(T):
            break
        if T[j] - T[i] < 700 and abs((rel[j] - rel[i]) / ((T[j] - T[i]) / 1000.0)) < 25 and R[i:j].max() < 0.9:
            settle = i; break
    if settle is None:
        return out
    out['ball_settled'] = round(T[settle] - t0, 1)
    out['ball_settle_rho_track'] = round(float(np.median(R[settle:settle + 20])), 3)
    out['ball_descent_ms'] = round(T[settle] - tl, 1)
    out['ball_rel_rotor_deg_in_descent'] = round(float(abs(rel[settle] - rel[leave])), 1)
    # contacts in the descent: sign changes of radial velocity (rho rising after falling, by > 0.025)
    seg = R[leave:settle + 1]
    k = 0; lo = seg[0]; hi = None
    for v in seg[1:]:
        if hi is None:
            if v < lo:
                lo = v
            elif v - lo > 0.025:
                k += 1; hi = v
        else:
            if v > hi:
                hi = v
            elif hi - v > 0.025:
                hi = None; lo = v
    out['ball_radial_rebounds'] = k
    return out


def main(device, dirs):
    rounds = []
    for d in dirs:
        d = d.rstrip('/')
        S = json.load(open(f'{d}/session.json'))
        variant = next((i.get('variant') for i in S['inputs'] if i['label'] == 'layout'), 'fixed')
        for r in json.load(open(f'{d}/wheel-blobs.json')):
            r['variant'] = variant; r['speed'] = S['speed']
            speed_icon = next((i.get('speedIcon') for i in S['inputs'] if i['label'] == 'speed-set'), '')
            r['speed_observed'] = 'fast' if 'fast' in (speed_icon or '') else 'normal' if 'normal' in (speed_icon or '') else None
            rounds.append(r)
    pre = []
    for r in rounds:
        allg = [p for q in r['recs'] for p in q[1]]
        if len(allg) < 30:
            pre.append(None); continue
        le = fit_rings(allg)
        T, X, Y = ball_track(r['recs'], le)
        rt, ra = rotor_series(r['recs'], le)
        pre.append((le, T, X, Y, rt, ra))
    track = {}
    for var in {r['variant'] for r in rounds}:
        pts = []
        for r, p in zip(rounds, pre):
            if p is None or r['variant'] != var:
                continue
            le, T, X, Y, _, _ = p
            for t, x, y in zip(T, X, Y):
                rho, _ = to_polar(x, y, le)
                if rho > 1.3 and t - r['t0'] < r['window'][0] + 4000:
                    pts.append((x, y))
        if len(pts) > 100:
            track[var] = fit_track_ellipse(pts)
    for r, p in zip(rounds, pre):
        if p is None or r['variant'] not in track:
            print(json.dumps({'session': r['session'], 'round': r['round'], 'error': 'no wheel or track'})); continue
        le, T, X, Y, rt, ra = p
        ev = round_events(r, track[r['variant']], le, T, X, Y, rt, ra)
        ev.update({'device': device, 'variant': r['variant'], 'speed_observed': r['speed_observed'],
                   'label_ellipse': [[round(v, 1) for v in le[0]], [round(v, 1) for v in le[1]], round(le[2], 1)],
                   'track_ellipse': [[round(v, 1) for v in track[r['variant']][0]], [round(v, 1) for v in track[r['variant']][1]], round(track[r['variant']][2], 1)]})
        print(json.dumps(ev))


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2:])
