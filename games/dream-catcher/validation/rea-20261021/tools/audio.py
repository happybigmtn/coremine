#!/usr/bin/env python3
"""audio.py SESSION_DIR -- audio onsets per round, on the capture's own wall clock.

audio.mka is the instance's private null-sink monitor recorded by FFmpeg with -copyts, so packet times are epoch
seconds. Onsets: spectral flux of the log-magnitude STFT (1024-point window, 5 ms hop), peaks above
median + 4 MAD of the session's flux, at least 40 ms apart. Per round (anchor = SPIN input) it reports:
  first_onset      the first onset after commit (the SPIN click / SpinStart cue)
  snaps            onsets between first_onset + 300 ms and the stop, and their intervals (the pointer's Snap cue,
                   throttled by the reference to 70-95 ms between snaps)
  last_snap        the last snap before the stop (relative to the stop)
  result_onset     the strongest onset in [stop - 250, stop + 1000] (result stinger: win or lose cue)
Writes SESSION_DIR/audio.json. Raw recorded times: Chromium's output latency is not removed (CM-36 measured the
headless chain at +0.3 ms, sd 6, after Chromium's scheduled output)."""
import sys, json, os, subprocess, numpy as np
d = sys.argv[1]
f = os.path.join(d, 'audio.mka')
start = float(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=start_time', '-of', 'csv=p=0', f], capture_output=True, text=True).stdout.strip()) * 1000
raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', f, '-ac', '1', '-ar', '48000', '-f', 'f32le', '-'], capture_output=True).stdout
x = np.frombuffer(raw, dtype=np.float32)
sr = 48000; hop = 240; win = 1024
n = (len(x) - win) // hop
w = np.hanning(win).astype(np.float32)
frames = np.lib.stride_tricks.as_strided(x, shape=(n, win), strides=(x.strides[0] * hop, x.strides[0]))
mag = np.log1p(np.abs(np.fft.rfft(frames * w, axis=1)) * 10)
flux = np.maximum(mag[1:] - mag[:-1], 0).sum(axis=1)
rms = np.sqrt((frames[1:] ** 2).mean(axis=1))
med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-9
thr = med + 4 * mad
peaks = []
for i in range(1, len(flux) - 1):
    if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1]:
        if peaks and (i - peaks[-1]) * hop / sr < 0.04:
            if flux[i] > flux[peaks[-1]]: peaks[-1] = i
            continue
        peaks.append(i)
t_of = lambda i: start + (i + 1) * hop / sr * 1000 + win / 2 / sr * 1000
on = [(t_of(i), float(flux[i])) for i in peaks]
R = json.load(open(os.path.join(d, 'rounds.json')))
S = json.load(open(os.path.join(d, 'session.json')))
spins = {r['round']: r['spin'] for r in S['rounds'] if 'spin' in r}
out = []
for b in R:
    c = spins[b['round']]
    if b['stop'] is None: continue
    stop = c + b['stop']
    after = [(t, v) for t, v in on if t > c]
    first = after[0][0] - c if after else None
    sn = [t for t, v in on if (c + (first or 0) + 300) < t < stop + 30]
    iv = list(np.diff(sn)) if len(sn) > 1 else []
    res = [(t, v) for t, v in on if stop - 250 <= t <= stop + 1000]
    ro = max(res, key=lambda z: z[1])[0] - stop if res else None
    out.append({'session': b['session'], 'round': b['round'], 'branch': b['branch'], 'speed': b['speed'], 'first_onset': None if first is None else round(first, 1), 'n_snaps': len(sn), 'last_snap_rel_stop': round(sn[-1] - stop, 1) if sn else None, 'snap_interval_ms': {'min': round(float(np.min(iv)), 1), 'median': round(float(np.median(iv)), 1), 'last5': [round(float(v), 1) for v in iv[-5:]]} if iv else None, 'result_onset_rel_stop': None if ro is None else round(ro, 1)})
json.dump({'audio_start_epoch_ms': start, 'duration_s': len(x) / sr, 'threshold': float(thr), 'n_onsets': len(on), 'rounds': out}, open(os.path.join(d, 'audio.json'), 'w'), indent=0)
for o in out: print(o)
