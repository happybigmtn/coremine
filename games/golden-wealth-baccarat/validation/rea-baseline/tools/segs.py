"""segs.py RAW ROUNDS_JSONL > segments.jsonl -- sound segments per round (music-muted sessions): contiguous 10 ms
frames whose RMS exceeds -60 dBFS (the bus is digitally silent between cues, about -117 dB), joined over gaps under
60 ms; each with start/end in ms from commit, peak dBFS and spectral centroid (Hz)."""
import json, sys, os
import numpy as np
from media import audio
RATE = 16000; F = 160
raw, rj = sys.argv[1:3]
cache = {}
for l in open(rj):
    r = json.loads(l)
    af = os.path.join(raw, r['session'], 'audio.mka')
    if not os.path.exists(af): continue
    if af not in cache: cache[af] = audio(af, RATE)
    pcm, at, _ = cache[af]
    c = r['commit_epoch']; end = c + (r['beats'].get('bets_open') or 20000) + 2500
    grid = np.arange(0, len(pcm), RATE // 10); tg = at(grid) * 1000.0
    if tg[0] > c - 1500 or tg[-1] < end: continue
    i0 = int(np.interp(c - 1500, tg, grid)); i1 = int(np.interp(end, tg, grid))
    x = pcm[i0:i1]; n = len(x) // F; fr = x[:n * F].reshape(n, F)
    rms = 20 * np.log10(np.sqrt((fr ** 2).mean(axis=1)) + 1e-9)
    t = at(np.arange(n) * F + i0) * 1000.0 - c
    on = rms > -60; segs = []; cur = None
    for i, m in enumerate(on):
        if m and cur is None: cur = i
        if not m and cur is not None:
            if segs and t[cur] - segs[-1][1] < 60: segs[-1][1] = t[i]
            else: segs.append([t[cur], t[i], cur, i])
            segs[-1][3] = i; cur = None
    out = []
    for s0, s1, a, b in segs:
        if s1 - s0 < 20: continue
        seg = x[a * F:b * F]; S = np.abs(np.fft.rfft(seg * np.hanning(len(seg)))); f = np.fft.rfftfreq(len(seg), 1 / RATE)
        out.append([round(float(s0)), round(float(s1)), round(float(rms[a:b].max()), 1), round(float((S * f).sum() / (S.sum() + 1e-9)))])
    print(json.dumps({'session': r['session'], 'round': r['round'], 'segments': out}))
