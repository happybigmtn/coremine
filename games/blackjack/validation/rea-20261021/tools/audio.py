#!/usr/bin/env python3
"""audio.py SESSION_DIR -> audio-onsets.json: onset times (epoch ms) from the null-sink recording.
Onsets: half-wave-rectified spectral flux (2048-pt FFT, 5 ms hop) above median + 4 MAD, 60 ms refractory.
The recording's container timestamps are wall clock (ffmpeg -copyts on the PipeWire monitor)."""
import json, subprocess, sys, numpy as np
d = sys.argv[1]
st = float(json.loads(subprocess.check_output(['ffprobe', '-v', 'error', '-show_entries', 'format=start_time', '-of', 'json', f'{d}/audio.mka']))['format']['start_time'])
raw = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', f'{d}/audio.mka', '-ac', '1', '-ar', '48000', '-f', 'f32le', '-'])
x = np.frombuffer(raw, dtype=np.float32)
hop, n = 240, 2048
win = np.hanning(n).astype(np.float32)
frames = (len(x) - n) // hop
prev = None; flux = np.zeros(frames, dtype=np.float32); rms = np.zeros(frames, dtype=np.float32)
for i in range(frames):
    seg = x[i * hop:i * hop + n]
    m = np.abs(np.fft.rfft(seg * win))[40:900]   # ~0.9-21 kHz
    if prev is not None: flux[i] = np.maximum(m - prev, 0).sum()
    prev = m; rms[i] = float(np.sqrt((seg ** 2).mean()))
med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-9
thr = med + 4 * 1.4826 * mad
on = []; last = -1e9
for i in range(1, frames - 1):
    if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1]:
        t = st * 1000 + (i * hop + n / 2) / 48.0
        if t - last > 60: on.append({'t': round(t, 1), 'flux': round(float(flux[i] / thr), 2), 'rms': round(float(rms[i]), 4)}); last = t
json.dump({'start_epoch_s': st, 'seconds': len(x) / 48000, 'threshold': float(thr), 'peak_rms': float(rms.max()), 'onsets': on}, open(f'{d}/audio-onsets.json', 'w'))
print(d, 'seconds', round(len(x) / 48000), 'onsets', len(on), 'peak rms', round(float(rms.max()), 4))
