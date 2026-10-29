"""Media helpers (copied from CM-36): decode a wall-clock-stamped Matroska capture (x11grab + pulse, -copyts)
into numpy frames and PCM with absolute epoch timestamps (seconds)."""
import json
import subprocess

import numpy as np


def frame_times(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time",
         "-of", "csv=p=0", path], capture_output=True, text=True, check=True).stdout
    return np.array([float(x) for x in out.split() if x.strip()])


def video_info(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                          "stream=width,height", "-of", "json", path], capture_output=True, text=True,
                         check=True).stdout
    s = json.loads(out)["streams"][0]
    return s["width"], s["height"]


def frames(path, crop=None, scale=None, gray=True, start=None, duration=None):
    """Yield frames (uint8 arrays). crop=(x,y,w,h) in source pixels, scale=(w,h) after crop.
    start/duration are epoch seconds (the stream carries copyts wall-clock pts)."""
    W, H = video_info(path)
    vf = []
    if crop:
        x, y, w, h = crop
        vf.append(f"crop={w}:{h}:{x}:{y}")
        W, H = w, h
    if scale:
        vf.append(f"scale={scale[0]}:{scale[1]}:flags=area")
        W, H = scale
    pix = "gray" if gray else "rgb24"
    cmd = ["ffmpeg", "-v", "error", "-copyts"]
    if start is not None:
        cmd += ["-ss", f"{start:.3f}"]
    cmd += ["-i", path]
    if duration is not None:
        cmd += ["-t", f"{duration:.3f}"]
    if vf:
        cmd += ["-vf", ",".join(vf)]
    cmd += ["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, "-"]
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    n = W * H * (1 if gray else 3)
    while True:
        b = p.stdout.read(n)
        if len(b) < n:
            break
        a = np.frombuffer(b, np.uint8)
        yield a.reshape(H, W) if gray else a.reshape(H, W, 3)
    p.wait()


def audio(path, rate=16000):
    """Mono float32 PCM plus a function mapping sample index -> epoch seconds. The mapping
    interpolates between packet pts (wall clock at capture), because the sink's sample clock
    drifts against the wall clock by about 0.3%."""
    out = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries",
                          "packet=pts_time,duration_time", "-of", "csv=p=0", path],
                         capture_output=True, text=True, check=True).stdout.split()
    pts, dur = [], []
    for line in out:
        a, b = line.split(",")[:2]
        pts.append(float(a)); dur.append(float(b))
    pts = np.array(pts); dur = np.array(dur)
    start_idx = np.concatenate([[0], np.cumsum(dur)[:-1]]) * rate
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-map", "0:a:0", "-ac", "1", "-ar", str(rate),
                          "-f", "f32le", "-"], capture_output=True, check=True).stdout
    pcm = np.frombuffer(raw, np.float32)
    def at(i):
        return np.interp(i, start_idx, pts, left=None, right=None) if np.ndim(i) else float(np.interp(i, start_idx, pts))
    return pcm, at, rate
