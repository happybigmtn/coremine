#!/usr/bin/env python3
"""felt.py OUT.json STILL.png:CANVAS_X,CANVAS_Y,CANVAS_W,CANVAS_H[:DPR] ... -- share of the canvas covered by
the green felt (pixels with G > R + 30 and G > 70 and B < G + 10), its bounding box in CSS px, and the
median sRGB of felt, rail (brown: R > G + 25 > B + 10) and the dark surround, measured on betting-view stills."""
import json, sys
import numpy as np
import cv2
out = {}
for arg in sys.argv[2:]:
    parts = arg.split(':'); f = parts[0]; x, y, w, h = map(float, parts[1].split(',')); dpr = float(parts[2]) if len(parts) > 2 else 1
    im = cv2.imread(f)[:, :, ::-1].astype(np.int32)
    X, Y, W, H = [int(round(v * dpr)) for v in (x, y, w, h)]
    c = im[Y:Y + H, X:X + W]
    R, G, B = c[..., 0], c[..., 1], c[..., 2]
    felt = (G > R + 30) & (G > 70) & (B < G + 10)
    rail = (R > G + 25) & (G > B + 10) & (R > 60)
    dark = (R + G + B) < 90
    ys, xs = np.nonzero(felt)
    # robust bbox: 1st-99th percentile of felt pixels
    bb = [float(np.percentile(xs, 1)) / dpr + x, float(np.percentile(ys, 1)) / dpr + y, float(np.percentile(xs, 99)) / dpr + x, float(np.percentile(ys, 99)) / dpr + y] if len(xs) else None
    med = lambda m: [int(np.median(c[..., i][m])) for i in range(3)] if m.any() else None
    out['/'.join(f.split('/')[-2:])] = {'canvas_css': [x, y, w, h], 'felt_share_of_canvas': round(float(felt.mean()), 3), 'rail_share': round(float(rail.mean()), 3),
                             'dark_share': round(float(dark.mean()), 3), 'felt_bbox_css_p1_p99': [round(v, 1) for v in bb] if bb else None,
                             'felt_median_srgb': med(felt), 'rail_median_srgb': med(rail)}
json.dump(out, open(sys.argv[1], 'w'), indent=1); print(json.dumps(out, indent=1))
