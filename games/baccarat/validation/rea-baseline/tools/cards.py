"""cards.py DEVICE SESSION_DIR -- per-frame card-slot features from the screencast (decode at idle priority).
For each slot it samples a patch at the slot's centre in the deal pose and writes [ts, slot, minch, redness]
to SESSION_DIR/card-features.npy (rows) for analyse.py. Slots are measured from this campaign's own stills."""
import json, sys
import cv2, numpy as np
SLOTS = {
    'desktop': {'P3': (411, 262, 'h'), 'P1': (516, 262, 'v'), 'P2': (604, 262, 'v'), 'B1': (849, 262, 'v'), 'B2': (937, 262, 'v'), 'B3': (1035, 262, 'h')},
}
dev, d = sys.argv[1], sys.argv[2]
F = json.load(open(f'{d}/frames.json')); ts = np.array([f['ts'] for f in F])
cap = cv2.VideoCapture(f'{d}/screencast.mkv')
rows = []; i = 0
sl = SLOTS[dev]
while True:
    ok, fr = cap.read()
    if not ok or i >= len(ts): break
    h, w = fr.shape[:2]; sx = w / (1440 if dev == 'desktop' else w); sy = sx
    for k, (x, y, o) in sl.items():
        hw, hh = (14, 10) if o == 'h' else (10, 14)
        p = fr[int((y - hh) * sy):int((y + hh) * sy), int((x - hw) * sx):int((x + hw) * sx)].astype(np.float32)
        b, g, r = p[..., 0].mean(), p[..., 1].mean(), p[..., 2].mean()
        mn = np.minimum(np.minimum(p[..., 0], p[..., 1]), p[..., 2]).mean()
        rows.append((ts[i], list(sl).index(k), mn, r - (g + b) / 2))
    i += 1
np.save(f'{d}/card-features.npy', np.array(rows))
print('frames', i)
