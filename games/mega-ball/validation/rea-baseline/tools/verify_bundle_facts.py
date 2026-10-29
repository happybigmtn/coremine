#!/usr/bin/env python3
"""verify_bundle_facts.py [BUNDLE] -- check every anchor/offset pair in ../bundle-facts.json against the
private bundle copy (default research/evidence/games-mega-ball-rea/bundle-app/rngmegabal.46724750.js in
the canonical checkout) and its SHA-256. Exit 1 on any mismatch."""
import hashlib, json, os, sys
here = os.path.dirname(os.path.abspath(__file__))
facts = json.load(open(os.path.join(here, '..', 'bundle-facts.json')))
import subprocess
root = subprocess.run(['git', 'rev-parse', '--path-format=absolute', '--git-common-dir'], cwd=here, capture_output=True, text=True).stdout.strip().removesuffix('/.git')
path = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('MB_BUNDLE', os.path.join(root, 'research/evidence/games-mega-ball-rea/bundle-app/rngmegabal.46724750.js'))
raw = open(path, 'rb').read()
ok = hashlib.sha256(raw).hexdigest() == facts['bundle']['sha256']
print('sha256', 'ok' if ok else 'MISMATCH')
text = raw.decode('utf8')
def walk(x, where=''):
    global ok
    if isinstance(x, dict):
        for k, v in x.items():
            if k.endswith('anchor') and isinstance(v, str):
                off = x.get(k.replace('anchor', 'offset'))
                good = off is not None and text[off:off + len(v)] == v
                ok = ok and good
                print(('ok ' if good else 'BAD'), where + '.' + k, off)
            walk(v, where + '.' + k)
walk(facts)
sys.exit(0 if ok else 1)
