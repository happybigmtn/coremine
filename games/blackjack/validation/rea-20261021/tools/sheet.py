#!/usr/bin/env python3
"""sheet.py SESSION_DIR ROUND STEP_MS SPAN_MS OUT.png -- contact sheet of screencast frames from the round's DEAL input,
each tile labelled with ms since DEAL and the motion fraction."""
import cv2, json, sys, numpy as np
d, rnd, step, span, outp = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
fr = json.load(open(f'{d}/frames.json')); s = json.load(open(f'{d}/session.json'))
cam = json.load(open(f'{d}/camera.json')) if len(sys.argv) < 7 else None
r = [x for x in s['rounds'] if x['round'] == rnd][0]; t0 = r['deal']
ts = np.array([f['ts'] for f in fr])
tiles = []
for k in range(0, span, step):
    i = int(np.argmin(np.abs(ts - (t0 + k))))
    im = cv2.imread(f"{d}/frames/{fr[i]['f']}"); im = cv2.resize(im, (360, 225))
    fx = cam['frac'][i] if cam and i < len(cam['frac']) else 0
    cv2.rectangle(im, (0, 0), (150, 22), (0, 0, 0), -1)
    cv2.putText(im, f'{round(ts[i]-t0)} {fx:.2f}', (4, 16), cv2.FONT_HERSHEY_SIMPLEX, 0.5, (255, 255, 255), 1)
    tiles.append(im)
cols = 6
while len(tiles) % cols: tiles.append(np.zeros_like(tiles[0]))
rows = [np.hstack(tiles[i:i + cols]) for i in range(0, len(tiles), cols)]
cv2.imwrite(outp, np.vstack(rows))
