"""CM-36 audio cues against visual cues. Usage:
  audio.py SESSION_DIR AUDIO_FILE ANALYSIS_JSONL > analysis/audio-<session>.jsonl
The audio file is a wall-clock stamped capture of the instance's own null-sink monitor (packet pts).
For each round it lists onsets (spectral flux peaks) and sustained broadband segments, in ms from the
commit, then names cues by their relation to the visual beats of the same round:
  roll_start / roll_end   the sustained broadband ball-roll sound (2-8 kHz band 9 dB over the
                          round's quiet level for at least 400 ms)
  onset_near_<beat>       the strongest onset within +-250 ms of a DOM or video beat
Calibration (av_calib.py, same capture chain): recorded audio lags the page's scheduled output time by
+9 ms (sd 5) and Chromium's own output latency is 24-32 ms, so an audio cue triggered on the same frame
as a DOM change appears about 40 ms after the DOM timestamp. Times here are raw recorded times; the
calibration is applied in the cadence notes, not here.
"""
import json
import sys

import numpy as np

from media import audio

RATE = 16000
N = 512
HOP = 80


def stft_db(x):
    w = np.hanning(N)
    idx = np.arange(0, len(x) - N, HOP)
    S = np.abs(np.fft.rfft(np.stack([x[i:i + N] * w for i in idx]), axis=1))
    return idx, 20 * np.log10(S + 1e-7)


def main(d, af, rows_path):
    d = d.rstrip('/')
    name = d.split('/')[-1]
    S = json.load(open(f'{d}/session.json'))
    spins = [i['t'] for i in S['inputs'] if i['label'] == 'spin']
    rows = {r['round']: r for r in (json.loads(l) for l in open(rows_path)) if r['session'] == name}
    pcm, at, rate = audio(af, RATE)
    freqs = np.fft.rfftfreq(N, 1 / RATE)
    hb = (freqs >= 2000) & (freqs <= 8000)
    for k, t0 in enumerate(spins):
        r = rows.get(k + 1)
        if not r:
            continue
        b = r['beats']
        end = t0 + (b.get('banner_gone') or 20000) + 2500
        # sample range by inverting the packet clock
        grid = np.arange(0, len(pcm), RATE // 10)
        tg = at(grid) * 1000.0
        i0 = int(np.interp(t0 - 1500, tg, grid)); i1 = int(np.interp(end, tg, grid))
        if i1 - i0 < RATE:
            continue
        seg = pcm[i0:i1]
        idx, db = stft_db(seg)
        tt = at(idx + i0) * 1000.0 - t0
        lin = 10 ** (db / 20)
        flux = np.maximum(np.diff(db, axis=0), 0).sum(axis=1)
        flux = np.concatenate([[0], flux])
        med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-6
        thr = med + 8 * mad
        on = []
        last = -1e9
        for i in range(1, len(flux) - 1):
            if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1] and tt[i] - last > 50:
                on.append((round(float(tt[i]), 1), round(float((flux[i] - med) / mad), 1)))
                last = tt[i]
        hi = 10 * np.log10((lin[:, hb] ** 2).sum(axis=1) + 1e-12)
        k10 = max(1, int(100 / (HOP / RATE * 1000)))
        hs = np.convolve(hi, np.ones(k10) / k10, mode='same')
        quiet = np.percentile(hs, 10)
        on_mask = hs > quiet + 12
        segs = []
        cur = None
        for i, m in enumerate(on_mask):
            if m and cur is None:
                cur = i
            elif not m and cur is not None:
                if tt[i] - tt[cur] >= 300:
                    segs.append((round(float(tt[cur]), 1), round(float(tt[i]), 1), round(float(hs[cur:i].max() - quiet), 1)))
                cur = None
        # join segments separated by short dips (< 250 ms): the roll fluctuates as the ball slows
        joined = []
        for sg in segs:
            if joined and sg[0] - joined[-1][1] < 250:
                joined[-1] = (joined[-1][0], sg[1], max(joined[-1][2], sg[2]))
            else:
                joined.append(sg)
        segs = joined
        res = b.get('result_banner')
        cues = {}
        roll = [sg for sg in segs if 0 <= sg[0] <= 2000]
        if roll:
            rl = max(roll, key=lambda q: q[1] - q[0])
            cues['roll_start'] = rl[0]
            cues['roll_end'] = rl[1]
            if res is not None:
                cues['roll_end_to_result'] = round(res - rl[1], 1)
        strong = [o for o in on if o[1] >= 20]
        cues['ui_click'] = next((o[0] for o in on if 0 <= o[0] <= 600), None)
        if res is not None and 'roll_start' in cues:
            imp = [o for o in strong if cues['roll_start'] + 2000 <= o[0] <= res + 300]
            if imp:
                cues['impact_first'] = imp[0][0]
                cues['impact_last'] = imp[-1][0]
                cues['impact_n'] = len(imp)
                cues['impact_last_to_result'] = round(res - imp[-1][0], 1)
        after = []
        if res is not None:
            gone = b.get('banner_gone') or (res + 8000)
            after = [(round(o[0] - res, 1), o[1]) for o in strong if res - 200 <= o[0] <= gone + 3000]
            post = [sg for sg in segs if res - 200 <= sg[0] <= gone + 800]
            cues['post_result_segments_rel_result'] = [(round(sg[0] - res, 1), round(sg[1] - res, 1)) for sg in post]
        cues['post_result_onsets_rel_result'] = after
        print(json.dumps({'session': name, 'round': k + 1, 'outcome': r.get('outcome'), 'quiet_db': round(float(quiet), 1),
                          'onsets': on, 'broadband_segments': segs, 'cues': cues}))


if __name__ == '__main__':
    main(*sys.argv[1:4])
