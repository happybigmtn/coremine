"""frames.py RAW SESSION COMMIT_EPOCH START_MS END_MS STEP_MS OUTDIR -- export screencast frames nearest to commit+t
(file name carries t in ms from commit), for contact sheets and stills. Frame i's epoch time is frames.json[i].ts."""
import cv2, json, sys, os, bisect
raw, sess, c, a, b, st, out = sys.argv[1:8]
c = float(c); a, b, st = int(a), int(b), int(st)
fr = json.load(open(os.path.join(raw, sess, 'frames.json'))); ts = [f['ts'] for f in fr]
os.makedirs(out, exist_ok=True)
want = {}
for t in range(a, b + 1, st):
    i = bisect.bisect_left(ts, c + t); i = min(max(i, 0), len(ts) - 1)
    if i > 0 and abs(ts[i - 1] - c - t) < abs(ts[i] - c - t): i -= 1
    want.setdefault(i, t)
cap = cv2.VideoCapture(os.path.join(raw, sess, 'screencast.mkv')); i = 0
while True:
    ok, img = cap.read()
    if not ok or i > max(want): break
    if i in want:
        t = want[i]; real = ts[i] - c
        cv2.imwrite(os.path.join(out, f't{t:+06d}_f{i:05d}_{real:+.0f}.jpg'), img)
    i += 1
