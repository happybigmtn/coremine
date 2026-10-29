#!/usr/bin/env python3
"""index.py EVIDENCE_ROOT OUT.json -- sanitized hash index of every retained capture file (path relative to
the evidence root, bytes, SHA-256) plus per-session summaries; no token, signature or entry URL is listed."""
import hashlib, json, os, sys
root, out = sys.argv[1:3]
files = []
for dp, dn, fn in os.walk(root):
    dn.sort()
    for f in sorted(fn):
        p = os.path.join(dp, f); rel = os.path.relpath(p, root)
        if 'private' in f: continue
        h = hashlib.sha256(open(p, 'rb').read()).hexdigest()
        files.append({'path': rel, 'bytes': os.path.getsize(p), 'sha256': h})
sessions = {}
for d in sorted(os.listdir(os.path.join(root, 'raw'))):
    s = os.path.join(root, 'raw', d, 'session.json')
    if os.path.exists(s):
        S = json.load(open(s))
        ft = S.get('frameTimes') or []
        import statistics as st
        dts = sorted(b - a for a, b in zip(ft, ft[1:]))
        sessions[d] = {'device': S['device'], 'rolls_requested': S['N'], 'rolls_recorded': len(S['rounds']), 'errors': sum(1 for r in S['rounds'] if r.get('error')),
                       'game_frame_time_ms': {'p50': round(dts[len(dts) // 2], 1), 'p95': round(dts[int(len(dts) * .95)], 1)} if dts else None,
                       'video': os.path.exists(os.path.join(root, 'raw', d, 'screencast.mkv')), 'audio': os.path.exists(os.path.join(root, 'raw', d, 'audio.mka'))}
json.dump({'root': 'research/evidence/games-craps-rea/', 'files': len(files), 'bytes': sum(f['bytes'] for f in files), 'sessions': sessions, 'index': files}, open(out, 'w'), indent=0)
print(len(files), sum(f['bytes'] for f in files) // 1e6, 'MB', len(sessions), 'sessions')
