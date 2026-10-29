"""signals.py RAW SESSION DEVICE -- per-frame pixel signals from a screencast (writes RAW/SESSION/signals.json):
  motion: mean |frame - previous| over a scenery region that shows only the room in every camera pose (camera moves)
  gold:   fraction of saturated gold pixels in the band where the five Golden cards stand (Golden-card arrivals)
  white:  fraction of near-white pixels over the felt (face-up playing cards)
Regions are fractions of the screencast frame per device, measured from this campaign's stills."""
import cv2, json, sys, os, numpy as np
REG = {  # x0, y0, x1, y1 as fractions of the frame
  'desktop': {'motion': (0.0, 0.13, 0.09, 0.55), 'gold': (0.28, 0.05, 0.72, 0.30), 'white': (0.18, 0.30, 0.82, 0.78)},
  'small':   {'motion': (0.0, 0.20, 0.09, 0.55), 'gold': (0.28, 0.14, 0.72, 0.38), 'white': (0.18, 0.36, 0.82, 0.76)},
  'portrait': {'motion': (0.0, 0.16, 0.12, 0.32), 'gold': (0.0, 0.0, 1.0, 0.12), 'white': (0.02, 0.30, 0.98, 0.58)},
  'landscape': {'motion': (0.0, 0.15, 0.08, 0.55), 'gold': (0.15, 0.05, 0.85, 0.40), 'white': (0.10, 0.25, 0.90, 0.80)},
}
# the five Golden-card slots in the betting pose (x centre, half width, y0, y1 as fractions of the frame)
SLOTS = {
  'desktop': [(x / 1440, 26 / 1440, 105 / 900, 185 / 900) for x in (535, 628, 720, 812, 905)],
  'small': [(x / 1024, 18 / 1024, 139 / 768, 196 / 768) for x in (380, 446, 512, 577, 643)],
}
raw, sess, dev = sys.argv[1:4]
R = REG[dev]
fr = json.load(open(os.path.join(raw, sess, 'frames.json')))
cap = cv2.VideoCapture(os.path.join(raw, sess, 'screencast.mkv'))
# phone screencasts arrive squeezed into a sub-rectangle of the frame (the emulated page drawn into the wider
# headless window surface): find the content box from frames 120-180 and take regions as fractions of it
box = None
if dev in ('portrait', 'landscape'):
    acc = None
    for _ in range(120): cap.read()  # the first ~100 frames still carry the unsqueezed first paint
    for _ in range(60):
        ok, img = cap.read()
        if not ok: break
        g = img.max(axis=2); acc = g if acc is None else np.maximum(acc, g)
    ys, xs = np.where(acc > 12); box = (int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1)
    cap.release(); cap = cv2.VideoCapture(os.path.join(raw, sess, 'screencast.mkv'))
def crop(img, r):
    h, w = img.shape[:2]; x0, y0, x1, y1 = r
    return img[int(y0 * h):int(y1 * h), int(x0 * w):int(x1 * w)]
out = []; prev = None; i = 0
while True:
    ok, img = cap.read()
    if not ok: break
    if box: img = img[box[1]:box[3], box[0]:box[2]]
    small = img if box else cv2.resize(img, (img.shape[1] // 2, img.shape[0] // 2), interpolation=cv2.INTER_AREA)
    m = crop(small, R['motion']).astype(np.int16)
    mot = float(np.abs(m - prev).mean()) if prev is not None and prev.shape == m.shape else 0.0
    prev = m
    g = crop(small, R['gold']).astype(np.int16); b, gg, r = g[..., 0], g[..., 1], g[..., 2]
    gold = float(((r > 190) & (gg > 140) & (b < 110) & (r - b > 110)).mean())
    wv = crop(small, R['white']).astype(np.int16); b, gg, r = wv[..., 0], wv[..., 1], wv[..., 2]
    white = float(((r > 215) & (gg > 215) & (b > 215)).mean())
    slots = []
    for (xc, hw, y0, y1) in SLOTS.get(dev, []):
        q = crop(small, (xc - hw, y0, xc + hw, y1)).astype(np.int16); b, gg, r = q[..., 0], q[..., 1], q[..., 2]
        slots.append(round(float(((r > 190) & (gg > 140) & (b < 110) & (r - b > 110)).mean()), 4))
    out.append([fr[i]['ts'] if i < len(fr) else None, round(mot, 3), round(gold, 5), round(white, 5), slots])
    i += 1
json.dump({'device': dev, 'content_box': box, 'regions': R, 'cols': ['ts', 'motion', 'gold', 'white', 'slots'], 'slots': SLOTS.get(dev), 'rows': out}, open(os.path.join(raw, sess, 'signals.json'), 'w'))
print(sess, 'frames', i, 'timestamps', len(fr))
