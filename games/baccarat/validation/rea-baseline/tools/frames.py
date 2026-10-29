"""frames.py SESSION_DIR OUT_DIR T_MS... -- extract the screencast frames nearest to times (ms after the last click
labelled anchor, or absolute with --abs) using frames.json (frame i <-> compositor epoch ms); names carry the offset."""
import json, subprocess, sys, os, bisect
d, out = sys.argv[1], sys.argv[2]; args = sys.argv[3:]
S = json.load(open(f'{d}/session.json')); F = json.load(open(f'{d}/frames.json'))
anchor_label = os.environ.get('ANCHOR', 'click'); idx = int(os.environ.get('ANCHOR_IDX', '-1'))
t0 = [i for i in S['inputs'] if i['label'] == anchor_label][idx]['t']
ts = [f['ts'] for f in F]
os.makedirs(out, exist_ok=True)
sel = []
for a in args:
    t = t0 + float(a); i = min(bisect.bisect_left(ts, t), len(ts) - 1)
    sel.append((i, a, ts[i] - t0))
sel = sorted({i: (i, a, r) for i, a, r in sel}.values())
expr = '+'.join(f'eq(n\\,{i})' for i, _, _ in sel)
tmp = os.path.join(out, '_f%04d.png')
subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', f'{d}/screencast.mkv', '-vf', f"select='{expr}'", '-fps_mode', 'passthrough', tmp], check=True)
for k, (i, a, real) in enumerate(sorted(sel)):
    os.replace(os.path.join(out, '_f%04d.png' % (k + 1)), os.path.join(out, f'f{int(real):+07d}ms.png'))
    print(i, a, round(real))
