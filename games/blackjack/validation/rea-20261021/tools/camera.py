#!/usr/bin/env python3
"""camera.py SESSION_DIR -> camera.json: per-frame global-motion fraction and detected camera moves.
A camera move = a run of frames where >= FRAC of the (downscaled, HUD-masked) frame changes by > THR grey levels
between consecutive frames, widened to where the fraction drops under 3 %; runs closer than 120 ms are merged."""
import cv2, json, sys, numpy as np
d = sys.argv[1]
fr = json.load(open(f'{d}/frames.json'))
prev = None; fracs = []
i = 0
for rec in fr:
    im = cv2.imread(f"{d}/frames/{rec['f']}")
    if im is None: break
    g = cv2.cvtColor(cv2.resize(im, (360, 225), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.int16)
    g = g[20:190, :]  # drop the wrapper bar and the bottom HUD band
    if prev is not None:
        fracs.append(float((np.abs(g - prev) > 6).mean()))
    else:
        fracs.append(0.0)
    prev = g; i += 1
n = min(len(fracs), len(fr))
ts = [fr[k]['ts'] for k in range(n)]
f = np.array(fracs[:n])
FRAC, LOW = 0.25, 0.03
moves = []; k = 0
while k < n:
    if f[k] >= FRAC:
        a = k
        while a > 0 and f[a - 1] >= LOW: a -= 1
        b = k
        while b + 1 < n and f[b + 1] >= LOW: b += 1
        moves.append([a, b]); k = b + 1
    else: k += 1
merged = []
for a, b in moves:
    if merged and ts[a] - ts[merged[-1][1]] < 120: merged[-1][1] = b
    else: merged.append([a, b])
out = [{'start': ts[a], 'end': ts[b], 'dur': round(ts[b] - ts[a]), 'peak': round(float(f[a:b + 1].max()), 3)} for a, b in merged if ts[b] - ts[a] >= 200]
json.dump({'frames': n, 'video_frames': len(fracs), 'moves': out, 'frac': [round(x, 3) for x in f.tolist()], 'ts': ts}, open(f'{d}/camera.json', 'w'))
print(d, n, len(fracs), 'moves', len(out))
