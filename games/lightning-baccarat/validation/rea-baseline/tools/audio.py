"""Audio cues of the Lightning Baccarat reference against the visual beats of the same round.

Usage: audio.py SESSION_DIR ANALYSIS_JSONL > audio-<session>.jsonl

The audio file (SESSION_DIR/audio.mka) is a wall-clock stamped capture of the browser instance's
own PulseAudio null-sink monitor (ffmpeg -copyts, packet pts). Onsets are spectral-flux peaks
(16 kHz mono, 512-point frames, 5 ms hop, threshold median + 8 MAD over the round). For each
visual beat of the round (analyse.py) the strongest onset within [-150, +400] ms of it is
reported as that beat's sound, with its offset from the beat. Times are raw recorded times: CM-36's
calibration of this capture chain puts a sound started on the frame of a DOM change about 30-40 ms
after the DOM stamp.
"""
import json
import sys

import numpy as np

from media import audio

RATE = 16000; N = 512; HOP = 80
BEATS = ['hud_out_start', 'lightning_first', 'lightning_last_settled', 'land_p1', 'land_b1', 'land_p2', 'land_b2',
         'land_third_player', 'land_third_banker', 'reveal_p1', 'reveal_p2', 'reveal_b1', 'reveal_b2',
         'reveal_third_player', 'reveal_third_banker', 'strike', 'result_banner', 'credit', 'bets_open']


def main(d, rows_path):
    S = json.load(open(f'{d}/session.json'))
    commits = [i['t'] for i in S['inputs'] if i.get('label') == 'deal']
    rows = [json.loads(l) for l in open(rows_path)]
    pcm, at, rate = audio(f'{d}/audio.mka', RATE)
    grid = np.arange(0, len(pcm), RATE // 10); tg = at(grid) * 1000.0
    w = np.hanning(N)
    for r, t0 in zip(rows, commits):
        end = t0 + (r.get('bets_open') or 15000) + 2500
        i0 = int(np.interp(t0 - 1000, tg, grid)); i1 = int(np.interp(end, tg, grid))
        if i1 - i0 < RATE: continue
        seg = pcm[i0:i1]
        idx = np.arange(0, len(seg) - N, HOP)
        db = 20 * np.log10(np.abs(np.fft.rfft(np.stack([seg[i:i + N] * w for i in idx]), axis=1)) + 1e-7)
        tt = at(idx + i0) * 1000.0 - t0
        flux = np.concatenate([[0], np.maximum(np.diff(db, axis=0), 0).sum(axis=1)])
        med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-6
        thr = med + 8 * mad
        on = []; last = -1e9
        for i in range(1, len(flux) - 1):
            if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1] and tt[i] - last > 40:
                on.append((round(float(tt[i]), 1), round(float((flux[i] - med) / mad), 1))); last = tt[i]
        near = {}
        for bt in BEATS:
            v = r.get(bt)
            if v is None: continue
            cand = [(s, t) for t, s in on if -150 <= t - v <= 400]
            if cand:
                s, t = max(cand)
                near[bt] = {'t': t, 'offset': round(t - v, 1), 'strength': s}
        rms = 20 * np.log10(np.sqrt(np.mean(seg ** 2)) + 1e-9)
        print(json.dumps({'session': r.get('session'), 'round': r['round'], 'rms_db': round(float(rms), 1), 'onsets': on, 'near': near}))


if __name__ == '__main__':
    main(sys.argv[1].rstrip('/'), sys.argv[2])
