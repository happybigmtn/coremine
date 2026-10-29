#!/usr/bin/env python3
"""index.py EVIDENCE_ROOT OUT.json -- sanitized index of the private evidence tree.

Every retained file is listed with its path, size and SHA-256, except files whose name contains
'.private.' (websocket bodies, entry URLs), which are counted by name only and never hashed, because
they can carry session identifiers. Also writes per-session summaries (device, speed, rounds, errors,
music muted, frame-time percentiles), the read-only demo probes (tools/probe.mjs) and MANIFEST.sha256 beside
the evidence.
"""
import hashlib, json, os, sys

root, out = sys.argv[1], sys.argv[2]
files, private = [], []
for dp, dn, fn in os.walk(root):
    dn.sort()
    for f in sorted(fn):
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, root)
        if rel == 'MANIFEST.sha256':
            continue
        if '.private.' in f:
            private.append(rel)
            continue
        h = hashlib.sha256()
        with open(p, 'rb') as fh:
            for chunk in iter(lambda: fh.read(1 << 20), b''):
                h.update(chunk)
        files.append({'path': rel, 'bytes': os.path.getsize(p), 'sha256': h.hexdigest()})
sessions = []
raw = os.path.join(root, 'raw')
for d in sorted(os.listdir(raw)) if os.path.isdir(raw) else []:
    sp = os.path.join(raw, d, 'session.json')
    if not os.path.exists(sp):
        continue
    s = json.load(open(sp))
    ft = sorted(s['frameTimes'])
    iv = sorted(b - a for a, b in zip(ft, ft[1:]) if b - a < 1000)
    q = lambda p: round(iv[int(p * (len(iv) - 1))], 1) if iv else None
    sessions.append({'session': d, 'device': s['device'], 'speed': s['speed'], 'bundles': s.get('bundles'),
                     'rounds': len(s['rounds']), 'errors': sum(1 for r in s['rounds'] if r.get('error')),
                     'music_muted': any(i.get('label') == 'music-muted' and i.get('muted') for i in s['inputs']),
                     'speed_confirmed': next((i.get('speedIcon') for i in s['inputs'] if i.get('label') == 'speed-set'), None),
                     'game_frame_ms': {'p50': q(.5), 'p90': q(.9), 'p99': q(.99)}})
probes = []
for d in sorted(os.listdir(raw)) if os.path.isdir(raw) else []:
    for f in sorted(os.listdir(os.path.join(raw, d))):
        if f.startswith('probe-') and f.endswith('.json'):
            pr = json.load(open(os.path.join(raw, d, f)))
            probes.append({'file': f'raw/{d}/{f}', 'iso': pr.get('iso'), 'url': pr.get('url'), 'game_frames': pr.get('iframes'),
                           'notice': [n for n in pr.get('notice', []) if len(n) < 200 and not n.startswith('.')]})
idx = {'schema_version': 1, 'probes': probes, 'root': 'research/evidence/games-mega-ball-rea (gitignored, private to the capturing node)',
       'files': len(files), 'bytes': sum(f['bytes'] for f in files), 'private_files_not_hashed': len(private),
       'private_file_names': sorted(set(os.path.basename(p) for p in private)), 'sessions': sessions, 'entries': files}
json.dump(idx, open(out, 'w'), indent=0)
with open(os.path.join(root, 'MANIFEST.sha256'), 'w') as m:
    for f in files:
        m.write(f"{f['sha256']}  {f['path']}\n")
print(out, len(files), 'files', idx['bytes'], 'bytes;', len(private), 'private not hashed;', len(sessions), 'sessions')
