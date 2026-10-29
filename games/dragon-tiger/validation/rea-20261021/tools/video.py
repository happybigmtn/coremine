"""Dragon Tiger REA video measures from a session's screencast (read-only analysis).

Per screencast frame (time = frames.json[i].ts, epoch ms) it computes, on a 360x225 copy:
  motion  - fraction of 12x12-px blocks in the middle band (rows 18-82 %, clear of HUD and roads)
            whose mean absolute difference from the previous frame exceeds 6 grey levels
            (a camera move changes most blocks; a card slide or chip changes a few);
  goldL/R - fraction of pixels in the lower-left / lower-right felt (rows 55-90 %) that are gold
            (OpenCV hue 12-32, saturation > 110, value > 110): a Tiger win turns the tiger art gold;
  redL/R  - the same for red (hue <= 6 or >= 172, saturation > 130, value > 90): a Dragon win turns the
            dragon art red.
Usage: python video.py SESSION_DIR  -> writes SESSION_DIR/video-measures.json
"""
import json, sys, subprocess, numpy as np, cv2

def measures(d):
    f = json.load(open(f'{d}/frames.json'))
    ts = np.array([x['ts'] for x in f])
    W, H = 360, 225
    p = subprocess.Popen(['ffmpeg', '-v', 'error', '-i', f'{d}/screencast.mkv', '-vf', f'scale={W}:{H}', '-f', 'rawvideo', '-pix_fmt', 'bgr24', '-'], stdout=subprocess.PIPE)
    prev = None; out = []
    r0, r1 = int(H * .18), int(H * .82); g0, g1 = int(H * .55), int(H * .90)
    i = 0
    while True:
        buf = p.stdout.read(W * H * 3)
        if len(buf) < W * H * 3: break
        fr = np.frombuffer(buf, np.uint8).reshape(H, W, 3)
        g = cv2.cvtColor(fr, cv2.COLOR_BGR2GRAY).astype(np.int16)
        mot = 0.0
        if prev is not None:
            dd = np.abs(g[r0:r1] - prev[r0:r1])
            hb, wb = (r1 - r0) // 12, W // 12
            blk = dd[:hb * 12, :wb * 12].reshape(hb, 12, wb, 12).mean(axis=(1, 3))
            mot = float((blk > 6).mean())
        hsv = cv2.cvtColor(fr[g0:g1], cv2.COLOR_BGR2HSV)
        gold = (hsv[..., 0] >= 12) & (hsv[..., 0] <= 32) & (hsv[..., 1] > 110) & (hsv[..., 2] > 110)
        red = ((hsv[..., 0] <= 6) | (hsv[..., 0] >= 172)) & (hsv[..., 1] > 130) & (hsv[..., 2] > 90)
        half = W // 2
        out.append([float(ts[i]) if i < len(ts) else None, round(mot, 4), round(float(gold[:, :half].mean()), 4), round(float(gold[:, half:].mean()), 4),
                    round(float(red[:, :half].mean()), 4), round(float(red[:, half:].mean()), 4)])
        prev = g; i += 1
    p.wait()
    return {'columns': ['t', 'motion', 'goldL', 'goldR', 'redL', 'redR'], 'frames': out, 'n_video': i, 'n_meta': len(ts)}

if __name__ == '__main__':
    d = sys.argv[1]
    m = measures(d)
    json.dump(m, open(f'{d}/video-measures.json', 'w'))
    print(d, 'frames', m['n_video'], 'meta', m['n_meta'])
