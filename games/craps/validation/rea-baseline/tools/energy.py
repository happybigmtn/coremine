#!/usr/bin/env python3
"""energy.py SESSION_DIR ROUND T0_MS T1_MS -- print the per-frame median/max patch energy (the camera-move
signal analyse.py uses) between T0 and T1 ms from that round's commit, for checking segment thresholds."""
import json, os, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import media
d, rnd, t0, t1 = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4])
S = json.load(open(os.path.join(d, 'session.json'))); c = [r for r in S['rounds'] if r['round'] == rnd][0]['commit']
fr = json.load(open(os.path.join(d, 'frames.json'))); ts = np.array([f['ts'] for f in fr]); W0, H0 = fr[0]['w'], fr[0]['h']
vw, vh = media.video_info(os.path.join(d, 'screencast.mkv')); sx, sy = vw / W0, vh / H0
box = (0, 110, W0, H0 - 160)
x0, y0, x1, y1 = [int(round(v)) for v in (box[0] * sx, box[1] * sy, box[2] * sx, box[3] * sy)]
prev = None
for k, f in enumerate(media.frames(os.path.join(d, 'screencast.mkv'), crop=(x0, y0, x1 - x0, y1 - y0), scale=(240, 160))):
    if k >= len(ts): break
    t = ts[k] - c
    f = f.astype(np.float32)
    if prev is not None and t0 <= t <= t1:
        p = np.abs(f - prev).reshape(8, 20, 12, 20).mean(axis=(1, 3))
        print(f'{t:8.0f} med {np.median(p):6.2f} max {p.max():6.2f}')
    prev = f
