"""audio.py SESSION_DIR -- time the reference's own sound cues in the session's null-sink recording (music muted in
the reference's Settings). Onsets: rises of the >600 Hz energy envelope (5 ms hop, adaptive threshold). Each onset is
labelled with the cue whose waveform (16 kHz mono, first 120 ms after its own onset) best matches the recording
within +-25 ms (normalized cross-correlation); unmatched onsets are kept as 'unlabelled'. Writes audio-cues.json:
{cue: [[epoch_ms, score], ...]}; the first sample is stamped with the pulse demuxer's wall clock (format start_time)."""
import json, subprocess, sys
import numpy as np
from scipy.signal import butter, sosfiltfilt, find_peaks
SR = 16000; HOP = 80
SND = '/home/r/Projects/edge/research/evidence/games-baccarat-rea/raw/bundle/sounds'
CUES = ['cards_slideCardFromShoe', 'cards_cardFlip', 'cards_cardsInHolder', 'chipstack', 'placeChip', 'selectChip', 'repeatDouble', 'undo', 'clickUIButton', 'clickingFail', 'tap', 'cards_shoeSlider', 'openPopup']
def load(p):
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', p, '-ac', '1', '-ar', str(SR), '-f', 'f32le', '-'], capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.float32).astype(np.float64)
sos = butter(4, 600, 'highpass', fs=SR, output='sos')
d = sys.argv[1]
start = float(json.loads(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=start_time', '-of', 'json', f'{d}/audio.mka'], capture_output=True, text=True).stdout)['format']['start_time'])
x = sosfiltfilt(sos, load(f'{d}/audio.mka'))
env = np.sqrt(np.convolve(x ** 2, np.ones(HOP) / HOP, 'same')[::HOP] + 1e-12)
le = 20 * np.log10(env)
rise = np.diff(le, prepend=le[0])
floor = np.percentile(le, 30)
pk, _ = find_peaks(rise, height=6, distance=int(0.06 * SR / HOP))
pk = [p for p in pk if le[min(p + 2, len(le) - 1)] > floor + 12]
T = {}
for cue in CUES:
    t = sosfiltfilt(sos, load(f'{SND}/{cue}.webm'))
    on = int(np.argmax(np.abs(t) > 0.1 * np.abs(t).max())); t = t[on:on + int(0.12 * SR)]
    T[cue] = (t - t.mean()) / (np.sqrt(((t - t.mean()) ** 2).sum()) + 1e-12)
out = {'_start_epoch_s': start, '_sr': SR, 'unlabelled': []}
for p in pk:
    s0 = p * HOP; best = ('unlabelled', 0.0, s0)
    for cue, t in T.items():
        for off in range(-400, 401, 8):
            a = s0 + off
            if a < 0 or a + len(t) > len(x): continue
            seg = x[a:a + len(t)]; n = np.sqrt(((seg - seg.mean()) ** 2).sum()) + 1e-12
            sc = float(np.dot(seg - seg.mean(), t) / n)
            if sc > best[1]: best = (cue, sc, a)
    lab = best[0] if best[1] >= 0.45 else 'unlabelled'
    out.setdefault(lab, []).append([round((start + best[2] / SR) * 1000, 1), round(best[1], 3)])
json.dump(out, open(f'{d}/audio-cues.json', 'w'))
print({k: len(v) for k, v in out.items() if not k.startswith('_')}, file=sys.stderr)
