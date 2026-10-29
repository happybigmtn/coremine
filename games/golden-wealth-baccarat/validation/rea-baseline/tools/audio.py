"""audio.py RAW ROUNDS_JSONL VIDEO_JSONL > audio.jsonl -- sound onsets per round from the instance's own null-sink
capture (SESSION/audio.mka, wall-clock packet stamps), in ms from the round's commit, then the onset nearest
each visual beat (+-200 ms). Spectral-flux onsets (512-point frames, 5 ms hop, 16 kHz mono); 'voice' segments are
sustained 250-3000 Hz energy 10 dB over the round's quiet level for 300-1500 ms within 1.5 s of the result.
Times are raw recorded times: a sound started on the frame of a DOM change records ~30-40 ms after it (CM-36)."""
import json, sys, os
import numpy as np
from media import audio
RATE, N, HOP = 16000, 512, 80
def stft_db(x):
    w = np.hanning(N); idx = np.arange(0, len(x) - N, HOP)
    S = np.abs(np.fft.rfft(np.stack([x[i:i + N] * w for i in idx]), axis=1))
    return idx, 20 * np.log10(S + 1e-7)
raw, rj, vj = sys.argv[1:4]
R = [json.loads(l) for l in open(rj)]; V = {(v['session'], v['round']): v for v in (json.loads(l) for l in open(vj))}
cache = {}
freqs = np.fft.rfftfreq(N, 1 / RATE); vb = (freqs >= 250) & (freqs <= 3000)
for r in R:
    af = os.path.join(raw, r['session'], 'audio.mka')
    if not os.path.exists(af): continue
    if af not in cache: cache[af] = audio(af, RATE)
    pcm, at, rate = cache[af]
    c = r['commit_epoch']; b = r['beats']; v = V.get((r['session'], r['round']), {})
    end = c + (b.get('bets_open') or 20000) + 1500
    grid = np.arange(0, len(pcm), RATE // 10); tg = at(grid) * 1000.0
    if tg[0] > c - 1000 or tg[-1] < end: continue
    i0 = int(np.interp(c - 1000, tg, grid)); i1 = int(np.interp(end, tg, grid))
    seg = pcm[i0:i1]; idx, db = stft_db(seg); tt = at(idx + i0) * 1000.0 - c
    flux = np.concatenate([[0], np.maximum(np.diff(db, axis=0), 0).sum(axis=1)])
    med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-6; thr = med + 8 * mad
    on = []; last = -1e9
    for i in range(1, len(flux) - 1):
        if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1] and tt[i] - last > 40:
            on.append((round(float(tt[i])), round(float((flux[i] - med) / mad), 1))); last = tt[i]
    lin = 10 ** (db / 20); ve = 10 * np.log10((lin[:, vb] ** 2).sum(axis=1) + 1e-12)
    k = 20; vs = np.convolve(ve, np.ones(k) / k, mode='same'); quiet = np.percentile(vs, 10)
    res = b.get('result'); voice = []
    if res is not None:
        m = vs > quiet + 10; cur = None
        for i, x in enumerate(m):
            if x and cur is None: cur = i
            elif not x and cur is not None:
                d = tt[i] - tt[cur]
                if 300 <= d <= 1500 and abs(tt[cur] - res) < 1500: voice.append((round(float(tt[cur])), round(float(tt[i]))))
                cur = None
    def near(t, w=200):
        if t is None: return None
        c2 = [o for o in on if abs(o[0] - t) <= w]
        return max(c2, key=lambda o: o[1])[0] - t if c2 else None
    beats = {'deal_input': -b.get('input_to_commit', 0), 'result': res, 'credit': b.get('credit'), 'bets_open': b.get('bets_open'),
             'cam_to_deal_start': v.get('cam_to_deal_start'), 'cam_to_table_start': v.get('cam_to_table_start')}
    for kk in range(1, 6): beats[f'golden_in_{kk}'] = v.get(f'golden_in_{kk}')
    for kk, f in enumerate(v.get('faces', [])): beats[f'face_{kk + 1}'] = f
    print(json.dumps({'session': r['session'], 'round': r['round'], 'music_muted': r['music_muted'], 'quiet_db': round(float(quiet), 1),
                      'onsets': on, 'voice': voice, 'near': {k2: near(t) for k2, t in beats.items()}}))
