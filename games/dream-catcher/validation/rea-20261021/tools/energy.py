#!/usr/bin/env python3
"""energy.py SESSION_DIR [x0 y0 x1 y1] -- per-frame mean absolute difference over a region of the screencast
(page CSS px of a 1440x900 frame by default: a strip of the lattice wall left of the wheel). Writes energy.json:
[[epoch_ms, energy], ...] using frames.json compositor timestamps."""
import sys, json, cv2, numpy as np
d = sys.argv[1]
box = list(map(int, sys.argv[2:6])) if len(sys.argv) >= 6 else [20, 200, 330, 470]
ft = json.load(open(f'{d}/frames.json'))
cap = cv2.VideoCapture(f'{d}/screencast.mkv')
prev = None; out = []; i = 0
while True:
    ok, fr = cap.read()
    if not ok: break
    h, w = fr.shape[:2]; sx = w / 1440 if w > 1000 else w / 390; sy = sx
    x0, y0, x1, y1 = [int(v * s) for v, s in zip(box, [sx, sy, sx, sy])]
    g = cv2.cvtColor(fr[y0:y1, x0:x1], cv2.COLOR_BGR2GRAY).astype(np.float32)
    if prev is not None and i < len(ft): out.append([ft[i]['ts'], float(np.mean(np.abs(g - prev)))])
    prev = g; i += 1
json.dump(out, open(f'{d}/energy.json', 'w'))
print('frames', i, 'timestamps', len(ft))
