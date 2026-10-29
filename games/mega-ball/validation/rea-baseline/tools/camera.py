#!/usr/bin/env python3
"""camera.py SESSION_DIR [REGION] -> per-round camera-motion segments (JSON lines).

Motion energy = mean absolute difference between consecutive screencast frames (grayscale, 1/4 scale)
inside REGION (x0,y0,x1,y1 in CSS px of the page; default per device: a wall area beside the machine (desktop: the right-hand wall), which shows only
static scenery unless the camera moves or the colour wall changes in the Mega Ball phase). A segment is
a run of frames whose energy is above 3% of the round's 99th-percentile energy plus a floor, merged
across gaps under 120 ms. Times are ms after the PLAY input. Needs numpy + opencv (tools/requirements.txt).
Energies are taken between consecutive source frames (frames.json) at their timestamps: an MB-26 capture
(video.json) holds each source frame over several video frames, so only the video frame where each one
starts is read (grab.video_starts); an older capture has one video frame per source frame.
"""
import json, sys, os
import numpy as np
import cv2
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from grab import video_starts

sdir = sys.argv[1]
s0 = json.load(open(os.path.join(sdir, 'session.json')))
PAGE = {'desktop': (1440, 900, '1160,130,1430,560'), 'small': (1024, 768, '830,190,1010,500'), 'portrait': (390, 844, '0,150,55,520'), 'landscape': (844, 390, '770,60,844,260')}[s0['device']]
region = tuple(int(x) for x in (sys.argv[2] if len(sys.argv) > 2 else PAGE[2]).split(','))
s = json.load(open(os.path.join(sdir, 'session.json')))
frames = json.load(open(os.path.join(sdir, 'frames.json')))
starts = video_starts(sdir, frames)
# the video frame each shown source frame starts at; a source frame replaced within the same video frame was never shown
shown = {}
for k, n in enumerate(starts):
    shown[n] = k
cap = cv2.VideoCapture(os.path.join(sdir, 'screencast.mkv'))
x0, y0, x1, y1 = region
energy, tlist = [], []
prev = None
n = 0
last = max(shown) if shown else -1
while n <= last:
    ok, fr = cap.read()
    if not ok:
        break
    if n in shown:
        h, w = fr.shape[:2]
        sx, sy = w / float(PAGE[0]), h / float(PAGE[1])
        crop = fr[int(y0 * sy):int(y1 * sy), int(x0 * sx):int(x1 * sx)]
        g = cv2.cvtColor(cv2.resize(crop, None, fx=0.25, fy=0.25, interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY).astype(np.float32)
        energy.append(0.0 if prev is None else float(np.mean(np.abs(g - prev))))
        tlist.append(frames[shown[n]]['ts'])
        prev = g
    n += 1
energy = np.array(energy); ts = np.array(tlist)
rounds = [r for r in s['rounds'] if 'play' in r and not r.get('error')]
for k, r in enumerate(rounds):
    t0 = r['play']
    t1 = rounds[k + 1]['buy'] if k + 1 < len(rounds) else t0 + 120000
    m = (ts >= t0 - 1500) & (ts <= t1)
    e = energy[m]; t = ts[m] - t0
    if len(e) < 10:
        continue
    thr = max(0.6, 0.03 * float(np.percentile(e, 99)))
    on = e > thr
    segs = []
    start = None
    for j in range(len(e)):
        if on[j] and start is None:
            start = j
        if (not on[j] or j == len(e) - 1) and start is not None:
            segs.append([float(t[start]), float(t[j]), float(e[start:j + 1].max())])
            start = None
    merged = []
    for sg in segs:
        if merged and sg[0] - merged[-1][1] < 120:
            merged[-1][1] = sg[1]; merged[-1][2] = max(merged[-1][2], sg[2])
        else:
            merged.append(sg)
    merged = [[round(a), round(b), round(b - a), round(pk, 2)] for a, b, pk in merged if b - a >= 150]
    print(json.dumps({'session': os.path.basename(sdir), 'round': r['round'], 'region': region, 'threshold': round(thr, 2), 'segments_start_end_dur_peak': merged}))
