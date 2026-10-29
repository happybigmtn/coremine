"""games-mega-ball-rea (from CM-36) matched-frame comparisons through REA 6.5.0's compare-web-screenshots (pixel metrics only).
Usage: rea_compare.py OUT_DIR NAME BEFORE.png AFTER.png [channel_threshold]"""
import base64, hashlib, json, os, subprocess, sys
out, name, a, b = sys.argv[1:5]
thr = sys.argv[5] if len(sys.argv) > 5 else '16'
os.makedirs(out, exist_ok=True)
def art(p, tag):
    data = open(p, 'rb').read()
    j = {'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data), 'media_type': 'image/png', 'data_base64': base64.b64encode(data).decode()}
    f = os.path.join(out, f'{name}-{tag}.artifact.json'); json.dump(j, open(f, 'w')); return f, j['sha256']
fa, ha = art(a, 'before'); fb, hb = art(b, 'after')
r = subprocess.run(['rea', 'compare-web-screenshots', fa, fb, '--channel-threshold', thr, '--format', 'json'], capture_output=True, text=True)
open(os.path.join(out, f'{name}.rea.json'), 'w').write(r.stdout)
os.remove(fa); os.remove(fb)
try:
    d = json.loads(r.stdout)
except Exception:
    print('ERR', r.stdout[:300], r.stderr[:300]); sys.exit(1)
def find(o, keys):
    if isinstance(o, dict):
        for k, v in o.items():
            if k in keys and not isinstance(v, (dict, list)): print(f'  {k} = {v}')
            find(v, keys)
    elif isinstance(o, list):
        for v in o: find(v, keys)
print(name, os.path.basename(a), ha[:12], '->', os.path.basename(b), hb[:12])
find(d, {'changed_pixel_ratio', 'changed_pixels', 'total_pixels', 'evidence_id', 'max_channel_delta', 'mean_channel_delta', 'width', 'height', 'dimensions_match'})
