"""hud.py LAYOUT_DIR > hud-boxes.json -- the HUD boxes that matter for layout, per device, from layout.mjs dumps
(page CSS px; the game frame's offset added), plus the 3D canvas and the felt's share of the canvas measured on the
matching betting-view screenshot (cloth = red-dominant pixels: R > 110, R > 2.2 G, R > 2.2 B)."""
import json, sys, os
KEY = ['game-3D-canvas', 'roads-layout', 'Bead-road', 'Big-road', 'golden-fee', 'multiplierBase', 'bet-limits-header', 'table-name', 'table-limits',
       'top-right-corner', 'volume-button', 'settings-button', 'help-button', 'fullscreen-button', 'balance-label', 'total-bet-label',
       'balance-value', 'total-bet-value', 'balance-label-one-line', 'undo-button', 'spin-button', 'spin-button-label', 'double-button',
       'chip-stack-wrapper', 'menu-button', 'clear-table-button', 'play-free-game-button', 'PlayerPrediction', 'BankerPrediction', 'gameCount']
d0 = sys.argv[1]; out = {}
for f in sorted(os.listdir(d0)):
    if not f.endswith('.json') or f.startswith('launch-'): continue
    name = f[:-5]; d = json.load(open(os.path.join(d0, f))); off = d['frameOffset']
    boxes = {}
    for r in d['roles']:
        if r['role'] in KEY and r['role'] not in boxes:
            b = r['box']; boxes[r['role']] = {'x': round(b[0] + off['x'], 1), 'y': round(b[1] + off['y'], 1), 'w': b[2], 'h': b[3], 'font': r['font'], 'color': r['color'], 'text': r['text']}
    cv = d['canvas']['css']; rec = {'page': d['page'], 'frame_viewport': d['viewport'], 'frame_dpr': d['dpr'], 'frame_offset': off,
                                    'canvas_css': [cv[0] + off['x'], cv[1] + off['y'], cv[2], cv[3]], 'canvas_backing': d['canvas']['backing'], 'boxes': boxes}
    png = os.path.join(d0, name + '.png')
    if os.path.exists(png):
        import cv2, numpy as np
        img = cv2.imread(png); sx = img.shape[1] / d['page']['viewport'][0]
        x, y, w, h = [int(round(v * sx)) for v in rec['canvas_css']]
        c = img[y:y + h, x:x + w].astype(np.int32); b, g, r = c[..., 0], c[..., 1], c[..., 2]
        cloth = (r > 110) & (r > 2.2 * g) & (r > 2.2 * b)
        rec['felt_share_of_canvas'] = round(float(cloth.mean()), 3)
        rows = np.where(cloth.mean(axis=1) > 0.2)[0]
        rec['felt_rows_fraction_of_canvas'] = [round(float(rows.min() / h), 3), round(float((rows.max() + 1) / h), 3)] if len(rows) else None
        rec['screenshot'] = os.path.basename(png)
    out[name] = rec
print(json.dumps(out, indent=1))
