"""Audio onsets for one round (spectral-flux peaks, method of CM-36 tools/audio.py) plus sustained
2-8 kHz segments (ball roll). Times are epoch ms of the capture's packet clock, returned relative
to the window start's commit by the caller. Raw recorded times: a sound started on the frame of a
DOM change is recorded about 30-40 ms after the DOM stamp (CM-36 calibration, same chain)."""
import numpy as np, subprocess
_cache = {}
def _load(af, rate=16000):
    if af in _cache: return _cache[af]
    out = subprocess.run(['ffprobe', '-v', 'error', '-select_streams', 'a:0', '-show_entries', 'packet=pts_time,duration_time', '-of', 'csv=p=0', af], capture_output=True, text=True).stdout.split()
    pts, dur = [], []
    for line in out:
        a, b = line.split(',')[:2]; pts.append(float(a)); dur.append(float(b))
    pts = np.array(pts); dur = np.array(dur); idx = np.concatenate([[0], np.cumsum(dur)[:-1]]) * rate
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', af, '-map', '0:a:0', '-ac', '1', '-ar', str(rate), '-f', 'f32le', '-'], capture_output=True).stdout
    pcm = np.frombuffer(raw, np.float32)
    _cache[af] = (pcm, idx, pts, rate); return _cache[af]
def onsets(af, t0, t1, N=512, HOP=80):
    pcm, idx, pts, rate = _load(af)
    if len(pcm) == 0: return None
    grid = np.arange(0, len(pcm), rate // 10); tg = np.interp(grid, idx, pts) * 1000
    i0 = int(np.interp(t0, tg, grid)); i1 = int(np.interp(t1, tg, grid))
    if i1 - i0 < rate: return None
    seg = pcm[i0:i1]; w = np.hanning(N); fr = np.arange(0, len(seg) - N, HOP)
    S = np.abs(np.fft.rfft(np.stack([seg[i:i + N] * w for i in fr]), axis=1)); db = 20 * np.log10(S + 1e-7)
    tt = np.interp(fr + i0, idx, pts) * 1000 - (t0 + 300)
    flux = np.concatenate([[0], np.maximum(np.diff(db, axis=0), 0).sum(axis=1)])
    med = np.median(flux); mad = np.median(np.abs(flux - med)) + 1e-6; thr = med + 8 * mad
    rms = 20 * np.log10(np.sqrt((S ** 2).mean(axis=1)) + 1e-9)
    on = []; last = -1e9
    for i in range(1, len(flux) - 1):
        if flux[i] > thr and flux[i] >= flux[i - 1] and flux[i] >= flux[i + 1] and tt[i] - last > 50:
            on.append((round(float(tt[i]), 1), round(float((flux[i] - med) / mad), 1), round(float(rms[min(i + 3, len(rms) - 1)]), 1))); last = tt[i]
    freqs = np.fft.rfftfreq(N, 1 / rate); hb = (freqs >= 2000) & (freqs <= 8000)
    hi = 10 * np.log10((S[:, hb] ** 2).sum(axis=1) + 1e-12); k10 = 20
    hs = np.convolve(hi, np.ones(k10) / k10, mode='same'); quiet = np.percentile(hs, 10)
    segs = []; cur = None
    for i, m in enumerate(hs > quiet + 12):
        if m and cur is None: cur = i
        elif not m and cur is not None:
            if tt[i] - tt[cur] >= 300: segs.append((round(float(tt[cur]), 1), round(float(tt[i]), 1)))
            cur = None
    j = []
    for s in segs:
        if j and s[0] - j[-1][1] < 250: j[-1] = (j[-1][0], s[1])
        else: j.append(s)
    return {'onsets': on, 'hf_segments': j, 'silent': bool(np.abs(seg).max() < 1e-4)}
