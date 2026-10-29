#!/usr/bin/env python3
"""rea_compare.py NAME BEFORE.png AFTER.png OUTDIR -- wrap two PNGs as REA screenshot artifacts and run
`rea compare-web-screenshots` (channel threshold 16); writes OUTDIR/NAME.rea.json (adapted from CM-36)."""
import base64, hashlib, json, os, subprocess, sys
name, a, b, out = sys.argv[1:5]
def art(p):
    data = open(p, 'rb').read()
    return {'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data), 'media_type': 'image/png', 'data_base64': base64.b64encode(data).decode()}
tmp = os.path.join(out, f'.{name}')
os.makedirs(tmp, exist_ok=True)
json.dump(art(a), open(f'{tmp}/a.json', 'w')); json.dump(art(b), open(f'{tmp}/b.json', 'w'))
r = subprocess.run(['rea', 'compare-web-screenshots', f'{tmp}/a.json', f'{tmp}/b.json', '--channel-threshold', '16', '--format', 'json'], capture_output=True, text=True)
os.remove(f'{tmp}/a.json'); os.remove(f'{tmp}/b.json'); os.rmdir(tmp)
res = json.loads(r.stdout) if r.stdout.strip().startswith('{') else {'error': r.stderr[-500:]}
res = {'name': name, 'before': os.path.relpath(a), 'after': os.path.relpath(b), 'result': res}
json.dump(res, open(os.path.join(out, f'{name}.rea.json'), 'w'), indent=1)
nr = res['result'].get('normalized_result', res['result'])
print(name, json.dumps({k: nr.get(k) for k in ('changed_pixel_ratio', 'changed_pixels', 'total_pixels', 'width', 'height')} if isinstance(nr, dict) else nr)[:300], res['result'].get('evidence_id'))
