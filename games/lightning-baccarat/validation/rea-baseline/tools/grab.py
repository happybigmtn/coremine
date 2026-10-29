"""Extract frames nearest given epoch-ms times from a screencast.mkv + frames.json into a contact sheet.
Usage: grab.py DIR OUT.png T1 T2 ... (epoch ms) [--scale 480]"""
import json, sys, subprocess
import numpy as np, cv2
d = sys.argv[1]; out = sys.argv[2]; ts = [float(x) for x in sys.argv[3:] if not x.startswith('--')]
f = json.load(open(f'{d}/frames.json')); times = np.array([x['ts'] for x in f])
idx = [int(np.argmin(abs(times - t))) for t in ts]
sel = '+'.join(f'eq(n\\,{i})' for i in idx)
W = int(next((a.split("=")[1] for a in sys.argv if a.startswith("--scale=")), 480))
raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', f'{d}/screencast.mkv', '-vf', f"select='{sel}',scale={W}:-2", '-fps_mode', 'passthrough', '-f', 'image2pipe', '-c:v', 'png', '-'], capture_output=True).stdout
imgs = []; p = 0
while True:
    a = raw.find(b'\x89PNG', p)
    if a < 0: break
    b = raw.find(b'\x89PNG', a + 8); b = len(raw) if b < 0 else b
    imgs.append(cv2.imdecode(np.frombuffer(raw[a:b], np.uint8), 1)); p = b
for im, i, t in zip(imgs, idx, ts):
    cv2.putText(im, f'#{i} {times[i]-ts[0]:+.0f}ms', (6, 20), cv2.FONT_HERSHEY_SIMPLEX, 0.55, (0, 255, 255), 2)
cols = 4; rows = [np.hstack(imgs[k:k + cols] + [np.zeros_like(imgs[0])] * (cols - len(imgs[k:k + cols]))) for k in range(0, len(imgs), cols)]
cv2.imwrite(out, np.vstack(rows))
print(len(imgs), 'frames', idx)
