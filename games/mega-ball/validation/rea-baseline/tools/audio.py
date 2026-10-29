#!/usr/bin/env python3
"""audio.py SESSION_DIR -> per-round audio onsets aligned to the DOM beats (JSON lines).

The session's audio.mka is the private null-sink monitor recorded by FFmpeg's pulse input, whose packet
timestamps are wall-clock (start_time = epoch seconds), so audio and the DOM observer share one clock.
Onsets: half-wave-rectified spectral flux (2048-sample frames, 256 hop at 48 kHz) above a running median
+ 3 MAD, minimum 60 ms apart. For each DOM beat we report the nearest onset after (beat - 150 ms), within
a window, as the cue's lag. Times are ms after the PLAY input. Raw recorded times: no latency correction
(see the README for the chain's calibration status). Needs numpy (tools/requirements.txt).
"""
import json, os, subprocess, sys
import numpy as np

sdir = sys.argv[1]
mka = os.path.join(sdir, 'audio.mka')
probe = json.loads(subprocess.check_output(['ffprobe', '-v', 'error', '-show_entries', 'format=start_time', '-of', 'json', mka]))
t_start = float(probe['format']['start_time']) * 1000.0
sr = 48000
pcm = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', mka, '-ac', '1', '-ar', str(sr), '-f', 'f32le', '-'])
x = np.frombuffer(pcm, dtype=np.float32)
n, hop = 2048, 256
win = np.hanning(n).astype(np.float32)
frames = np.lib.stride_tricks.sliding_window_view(x, n)[::hop]
spec = np.abs(np.fft.rfft(frames * win, axis=1))
logs = np.log1p(spec * 100)
flux = np.maximum(0, np.diff(logs, axis=0)).sum(axis=1)
rms = np.sqrt((frames ** 2).mean(axis=1))[1:]
ft = t_start + (np.arange(len(flux)) + 1) * hop / sr * 1000.0 + n / 2 / sr * 1000.0
k = 200
med = np.array([np.median(flux[max(0, i - k):i + k]) for i in range(0, len(flux), 50)])
med = np.repeat(med, 50)[:len(flux)]
mad = np.median(np.abs(flux - np.median(flux))) + 1e-6
peaks = []
for i in range(1, len(flux) - 1):
    if flux[i] > med[i] + 3 * mad * 1.4826 and flux[i] >= flux[i - 1] and flux[i] > flux[i + 1]:
        if peaks and ft[i] - peaks[-1][0] < 60:
            if flux[i] > peaks[-1][1]:
                peaks[-1] = (ft[i], float(flux[i]), float(rms[i]))
            continue
        peaks.append((ft[i], float(flux[i]), float(rms[i])))
onsets = np.array([p[0] for p in peaks])

s = json.load(open(os.path.join(sdir, 'session.json')))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from analyse import analyse  # noqa: E402
recs = {r['round']: r for r in analyse(sdir)}
muted = any(i.get('label') == 'music-muted' and i.get('muted') for i in s['inputs'])
for r in s['rounds']:
    if r.get('error') or r['round'] not in recs:
        continue
    t0 = r['play']
    rec = recs[r['round']]
    b = rec['beats']
    def lag(beat_ms, window=1500):
        if beat_ms is None:
            return None
        t = t0 + beat_ms
        c = onsets[(onsets >= t - 150) & (onsets <= t + window)]
        return None if len(c) == 0 else round(float(c[0] - t), 1)
    inround = [(round(p[0] - t0, 1), round(p[1], 1)) for p in peaks if t0 - 1500 <= p[0] <= t0 + (b.get('bets_reopen') or 40000) + 1500]
    out = {
        'session': os.path.basename(sdir), 'round': r['round'], 'speed': s['speed'], 'music_muted': muted,
        'audio_start_epoch_ms': round(t_start, 1),
        'lag_after_play_input': lag(0, 800),
        'lag_after_ball_dom': [lag(b.get(f'ball_{k}'), 700) for k in range(1, 21)],
        'lag_after_mega_header': lag(b.get('mega_header'), 6000),
        'lag_after_counter_start': lag(b.get('mega_counter_start'), 1500),
        'lag_after_mega_number': lag(b.get('mega_ball_number_1'), 1500),
        'lag_after_balance_settled': lag(b.get('balance_settled') or b.get('result_tile_in'), 2000),
        'onsets_ms_strength': inround,
    }
    print(json.dumps(out))
