"""Measure A/V offsets from the calibration capture: flash onsets (video) and 1 kHz beep onsets (audio)
against the page's own epoch stamps. Usage: av_calib.py calib.mkv calib.json"""
import json, sys
import numpy as np
from media import frame_times, frames, audio
mkv, js = sys.argv[1:3]
cal = json.load(open(js))
try:
    ft = frame_times(mkv)
    lum = np.array([f.mean() for f in frames(mkv, scale=(64, 40))])
    on = [ft[i] for i in range(1, len(lum)) if lum[i] > 128 and lum[i - 1] <= 128]
except Exception:   # audio-only capture (headless instance): no video stream
    ft = np.array([0.0, 1.0]); on = []
pcm, at, rate = audio(mkv)
win = int(rate * 0.002)
env = np.sqrt(np.convolve(pcm ** 2, np.ones(win) / win, mode="same"))
thr = 0.05
idx = np.where((env[1:] > thr) & (env[:-1] <= thr))[0]
beeps = []
for i in idx:
    t = at(i)
    if not beeps or t - beeps[-1] > 0.3:
        beeps.append(t)
res = []
for k, c in enumerate(cal):
    fv = min(on, key=lambda t: abs(t - c["flashEpoch"] / 1000)) if on else None
    ba = min(beeps, key=lambda t: abs(t - c["beepEpoch"] / 1000)) if beeps else None
    res.append({"flash_video_minus_page_ms": round((fv - c["flashEpoch"] / 1000) * 1000, 1) if fv else None,
                "beep_audio_minus_page_ms": round((ba - c["beepEpoch"] / 1000) * 1000, 1) if ba else None,
                "beep_minus_flash_recorded_ms": round((ba - fv) * 1000, 1) if fv and ba else None})
dur_pkts = len(pcm) / rate
print(json.dumps({"frames": len(ft), "fps": round((len(ft) - 1) / (ft[-1] - ft[0]), 2), "audio_seconds": round(dur_pkts, 3),
                  "audio_span_by_pts": None, "rows": res}, indent=1))
