#!/usr/bin/env python3
"""grab.py SESSION_DIR ROUND BEAT [OFFSET_MS] OUT.png -- extract the screencast frame nearest to a DOM beat
(analyse.py beat names, ms after PLAY) plus an offset, for citation stills of moments not caught by screenshots."""
import json, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))


def video_starts(sdir, frames):
    """The video frame at which each source frame (frames.json) starts. MB-26 captures (video.json) put
    the video on a constant-fps real-time timeline; older captures wrote one video frame per source frame."""
    p = os.path.join(sdir, 'video.json')
    if not os.path.exists(p):
        return list(range(len(frames)))
    v = json.load(open(p))
    if v.get('starts'):
        return v['starts']
    t0, fps = v['firstTs'], v['fps']
    return [int((f['ts'] - t0) * fps / 1000 + 0.5) for f in frames]


def grab_at(sdir, t, out):
    """Writes the video frame where the shown source frame nearest to epoch ms `t` starts to `out`;
    returns {frame (video frame index), source (frames.json index), dt_ms (that source frame's ts - t)}.
    Source frames that start in the same video frame replace each other: the encoder keeps the last
    (capture-lib.mjs), so only that one is shown and only shown frames are candidates (codex-cd33abea)."""
    fr = json.load(open(os.path.join(sdir, 'frames.json')))
    shown = {}
    for k, n in enumerate(video_starts(sdir, fr)):
        shown[n] = k
    i = min(shown.values(), key=lambda k: abs(fr[k]['ts'] - t))
    n = video_starts(sdir, fr)[i]
    subprocess.check_call(['ffmpeg', '-v', 'error', '-y', '-i', os.path.join(sdir, 'screencast.mkv'), '-vf', f'select=eq(n\\,{n})', '-fps_mode', 'passthrough', '-frames:v', '1', out])
    return {'frame': n, 'source': i, 'dt_ms': round(fr[i]['ts'] - t, 1)}


def main(argv):
    from analyse import analyse
    sdir, rnd, beat = argv[1], int(argv[2]), argv[3]
    off = float(argv[4]) if len(argv) > 5 else 0.0
    out = argv[-1]
    s = json.load(open(os.path.join(sdir, 'session.json')))
    r = next(x for x in analyse(sdir) if x['round'] == rnd)
    t0 = next(x['play'] for x in s['rounds'] if x['round'] == rnd)
    g = grab_at(sdir, t0 + r['beats'][beat] + off, out)
    print(out, 'frame', g['frame'], 'source', g['source'], 'dt_ms', g['dt_ms'])


if __name__ == '__main__':
    main(sys.argv)
