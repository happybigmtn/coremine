"""games-local LBJ audio cues against visual cues (after CM-36's audio.py).
Usage: audio.py ROUNDS_JSONL SESSION_DIR... > audio.jsonl
Each session's audio.mka is a wall-clock stamped capture of the campaign's private null-sink monitor
(Music bus muted in the reference's own Settings). For each round: spectral-flux onsets in ms from the
DEAL press, and for every visual event (card landing, decision press, result, betting open...) the
strongest onset within -150..+400 ms of it. Raw recorded times; the capture chain adds about 30-40 ms
(CM-36 calibration on the same machine and Chromium build)."""
import json
import os
import sys

import numpy as np

from media import audio

RATE = 16000; N = 512; HOP = 80


def stft_db(x):
    w = np.hanning(N)
    idx = np.arange(0, len(x) - N, HOP)
    S = np.abs(np.fft.rfft(np.stack([x[i:i + N] * w for i in idx]), axis=1))
    return idx, 20 * np.log10(S + 1e-7)


def main(rows_path, dirs):
    rows = [json.loads(l) for l in open(rows_path) if l.strip()]
    for d in dirs:
        d = d.rstrip('/'); name = os.path.basename(d)
        af = f'{d}/audio.mka'
        if not os.path.exists(af):
            continue
        pcm, at, rate = audio(af, RATE)
        grid = np.arange(0, len(pcm), RATE // 10); tg = at(grid) * 1000.0
        for r in [r for r in rows if r['session'] == name and 'error' not in r]:
            t0 = r['t0']; end = t0 + max([e[0] for e in r['events']] + [0]) + 3000
            i0 = int(np.interp(t0 - 1000, tg, grid)); i1 = int(np.interp(end, tg, grid))
            if i1 - i0 < RATE:
                continue
            seg = pcm[i0:i1]
            if float(np.abs(seg).max()) < 1e-4:
                print(json.dumps({'session': name, 'round': r['round'], 'silent': True})); continue
            idx, db = stft_db(seg)
            tt = at(idx + i0) * 1000.0 - t0
            flux = np.concatenate([[0], np.maximum(np.diff(db, axis=0), 0).sum(axis=1)])
            med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-6
            thr = med + 8 * mad
            on = []; last = -1e9
            for i in range(1, len(flux) - 1):
                if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1] and tt[i] - last > 40:
                    on.append((round(float(tt[i]), 1), round(float((flux[i] - med) / mad), 1))); last = tt[i]
            near = []
            for ms, kind in r['events']:
                c = [(t, s) for t, s in on if ms - 150 <= t <= ms + 400]
                if c:
                    t, s = max(c, key=lambda x: x[1])
                    near.append({'event': kind, 'event_ms': ms, 'onset_offset': round(t - ms, 1), 'strength': s})
                else:
                    near.append({'event': kind, 'event_ms': ms, 'onset_offset': None})
            print(json.dumps({'session': name, 'round': r['round'], 'onsets': on, 'near': near}))


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2:])
