"""camera.py DEVICE SESSION_DIR -- stores every screencast frame as a small grayscale thumbnail (96x60, with the HUD
bands and the card band masked) in thumbs.npy, stamped from frames.json; analyse.py measures camera moves as the
normalised distance between each thumbnail and the round's own betting-pose and deal-pose references."""
import json, sys
import cv2, numpy as np
dev, d = sys.argv[1], sys.argv[2]
F = json.load(open(f'{d}/frames.json')); ts = np.array([f['ts'] for f in F])
cap = cv2.VideoCapture(f'{d}/screencast.mkv'); th = []; i = 0
while True:
    ok, fr = cap.read()
    if not ok or i >= len(ts): break
    h, w = fr.shape[:2]
    g = cv2.cvtColor(fr, cv2.COLOR_BGR2GRAY)
    if dev == 'desktop':
        g = g[int(h * 0.12):int(h * 0.84)].copy()   # drop the top HUD/roads band and the wallet bar
        hh = g.shape[0]; g[int(hh * 0.15):int(hh * 0.45), int(w * 0.25):int(w * 0.78)] = 0  # card band
    th.append(cv2.resize(g, (96, 60), interpolation=cv2.INTER_AREA).astype(np.float16)); i += 1
np.save(f'{d}/thumbs.npy', np.array(th)); np.save(f'{d}/thumbs-ts.npy', ts[:len(th)]); print('frames', i)
