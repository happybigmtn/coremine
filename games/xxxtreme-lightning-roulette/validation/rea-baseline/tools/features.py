#!/usr/bin/env python3
"""Per-frame video features of one session's screencast (cached as features.npz in the session).

features.py SESSION_DIR DEVICE
The screencast (screencast.mkv) is decoded at quarter resolution; frame i's epoch time is
frames.json[i].ts. Features, all in page CSS pixels scaled to the decoded frame:
  e_all   mean absolute grey difference to the previous frame over the canvas (camera moves)
  e_band  the same over the band above the table where the multiplier tombstones rise (overview pose)
  v_felt  share of near-white/gold pixels over the outside-bet rows of the betting view (gathering bars)
  v_band  share of saturated red or bright pixels in the tombstone band
Read-only: nothing here touches the reference.
"""
import json, subprocess, sys
import numpy as np
d, dev = sys.argv[1], sys.argv[2]
# ROIs as (x0, y0, x1, y1) in page CSS px. Desktop measured on raw/stills-desktop/betting-1440.png and
# raw/probe-normal/sheet-r2-early.png; portrait on raw/launch-portrait/p1.png.
ROI = {
  'desktop': {'canvas': (0, 70, 1440, 878), 'felt': (300, 560, 1200, 712), 'band': (380, 150, 1100, 330), 'sc': (1440, 900)},
  'portrait': {'canvas': (0, 45, 390, 844), 'felt': (78, 120, 160, 650), 'band': (30, 90, 360, 300), 'sc': (390, 844)},
  # landscape measured on raw/lookdev/stills/l844-betting.png (outside-bet rows of the flat board)
  'landscape': {'canvas': (0, 0, 844, 390), 'felt': (165, 172, 710, 247), 'band': (560, 120, 844, 360), 'sc': (844, 390)},
}[dev]
f = json.load(open(f'{d}/frames.json'))
ts = np.array([x['ts'] for x in f])
W0, H0 = f[0]['w'], f[0]['h']  # device px of the screencast frame
cssw, cssh = ROI['sc']
w, h = 360, int(round(360 * H0 / W0))
k = w / cssw
def box(r):
    x0, y0, x1, y1 = r
    return slice(int(y0 * k), int(y1 * k)), slice(int(x0 * k), int(x1 * k))
cmd = ['ffmpeg', '-v', 'error', '-i', f'{d}/screencast.mkv', '-vf', f'scale={w}:{h}:flags=area', '-fps_mode', 'passthrough', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-']
p = subprocess.Popen(cmd, stdout=subprocess.PIPE)
n = w * h * 3
C, F, B = box(ROI['canvas']), box(ROI['felt']), box(ROI['band'])
prev = None; rows = []
while True:
    b = p.stdout.read(n)
    if len(b) < n: break
    a = np.frombuffer(b, np.uint8).reshape(h, w, 3).astype(np.int16)
    g = a.mean(axis=2)
    if prev is None: ea = eb = 0.0
    else:
        dd = np.abs(g - prev); ea = float(dd[C].mean()); eb = float(dd[B].mean())
    prev = g
    fe = a[F]; mx = fe.max(axis=2)
    vf = float(((mx > 215) & (fe.min(axis=2) > 120)).mean())
    ba = a[B]; r, gg, bb = ba[..., 0], ba[..., 1], ba[..., 2]
    vb = float((((r > 170) & (gg < 90) & (bb < 90)) | (ba.min(axis=2) > 200)).mean())
    rows.append((ea, eb, vf, vb))
p.wait()
m = min(len(rows), len(ts))
A = np.array(rows[:m])
np.savez(f'{d}/features.npz', ts=ts[:m], e_all=A[:, 0], e_band=A[:, 1], v_felt=A[:, 2], v_band=A[:, 3])
print(d, m, 'frames', len(rows), 'decoded', len(ts), 'stamps')
