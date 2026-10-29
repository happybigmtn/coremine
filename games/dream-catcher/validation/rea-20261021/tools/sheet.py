#!/usr/bin/env python3
"""sheet.py EXPLORE_DIR OUT.png W H COLS -- labelled contact sheet of an explore.mjs still series (time from the last input)."""
import sys, json, cv2, numpy as np
d, out, W, H, C = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
x = json.load(open(d + '/explore.json')); t0 = x['inputs'][-1]['t']
tiles = []
for t, f in x['shots']:
    im = cv2.resize(cv2.imread(d + '/' + f), (W, H)); cv2.putText(im, f'{(t - t0) / 1000:+.2f}s', (6, H - 8), cv2.FONT_HERSHEY_SIMPLEX, 0.6, (255, 255, 255), 2); tiles.append(im)
while len(tiles) % C: tiles.append(np.zeros_like(tiles[0]))
cv2.imwrite(out, np.vstack([np.hstack(tiles[i:i + C]) for i in range(0, len(tiles), C)]))
