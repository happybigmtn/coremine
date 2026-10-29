"""index.py EVIDENCE_ROOT OUT.json -- sanitized index of the private captures: every retained file's path, bytes and
SHA-256, except files named *.private.* (entry URLs, config/setup bodies, websocket logs carry demo tokens and session
identifiers): those are counted per session, never listed by name content or hash. Also per-session frame-time
quality (the game's own rAF intervals) and round counts."""
import hashlib, json, os, sys
import numpy as np
root, out = sys.argv[1], sys.argv[2]
files, private, sessions = [], 0, {}
for dp, dn, fn in os.walk(root):
    dn.sort()
    for f in sorted(fn):
        p = os.path.join(dp, f); rp = os.path.relpath(p, root)
        if '.private.' in f:
            private += 1; continue
        h = hashlib.sha256()
        with open(p, 'rb') as fh:
            for chunk in iter(lambda: fh.read(1 << 20), b''): h.update(chunk)
        files.append({'path': rp, 'bytes': os.path.getsize(p), 'sha256': h.hexdigest()})
        if f == 'session.json':
            S = json.load(open(p)); ft = np.diff(np.array(S.get('frameTimes') or [0, 0])); ft = ft[(ft > 0) & (ft < 1000)]
            sessions[os.path.dirname(rp)] = {'device': S.get('device'), 'mode': S.get('mode'), 'rounds': len(S.get('rounds', [])),
                'errors': sum(1 for r in S.get('rounds', []) if r.get('error')),
                'frame_ms': {q: round(float(np.percentile(ft, v)), 1) for q, v in (('p50', 50), ('p90', 90), ('p99', 99))} if len(ft) else None}
json.dump({'root': 'research/evidence/games-baccarat-rea (private, gitignored)', 'files': files, 'private_files_withheld': private, 'sessions': sessions}, open(out, 'w'), indent=1)
print(len(files), 'files', private, 'private withheld', len(sessions), 'sessions')
