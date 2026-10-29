#!/usr/bin/env python3
"""index.py EVIDENCE_DIR OUT.json -- sanitize the private capture store and write its index.

Sanitize first: delete every response body of a session endpoint (start, setup, config, log, entry, style,
banner, track: their bodies carry the demo balance token or session identifiers) and every *.private.txt
(the demo entry URL). Then index every remaining file (path, bytes, SHA-256) and every timed session (device,
speed, rounds, errors, game rAF frame-time percentiles, screencast delivery rate). The index holds no token,
signature, balance identifier or URL query."""
import sys, os, json, hashlib, re
import statistics as st
root, out = sys.argv[1:3]
SESSION = re.compile(r'^[0-9a-f]{12}-(start|setup|config|log|logout|entry.*|style|banner|track)$')
removed = []
for dp, dn, fn in os.walk(root):
    for f in fn:
        p = os.path.join(dp, f)
        if f.endswith('.private.txt') or (os.path.basename(dp) == 'bodies' and SESSION.match(f)):
            os.remove(p); removed.append(os.path.relpath(p, root))
files = []
for dp, dn, fn in os.walk(root):
    for f in sorted(fn):
        p = os.path.join(dp, f); h = hashlib.sha256()
        with open(p, 'rb') as fh:
            for b in iter(lambda: fh.read(1 << 20), b''): h.update(b)
        files.append({'path': os.path.relpath(p, root), 'bytes': os.path.getsize(p), 'sha256': h.hexdigest()})
sessions = []
for dp, dn, fn in sorted(os.walk(os.path.join(root, 'raw'))):
    if 'session.json' not in fn: continue
    S = json.load(open(os.path.join(dp, 'session.json')))
    ft = S.get('frameTimes') or []
    d = sorted(b - a for a, b in zip(ft, ft[1:]) if 0 < b - a < 1000)
    q = lambda p: round(d[min(len(d) - 1, int(p * len(d)))], 1) if d else None
    sc = None
    if os.path.exists(os.path.join(dp, 'frames.json')):
        F = json.load(open(os.path.join(dp, 'frames.json')))
        if len(F) > 1: sc = round((len(F) - 1) / ((F[-1]['ts'] - F[0]['ts']) / 1000), 1)
    sessions.append({'session': os.path.relpath(dp, root), 'device': S['device'], 'speed': S['speed'], 'rounds': len(S['rounds']),
                     'errors': sum(1 for r in S['rounds'] if r.get('error')), 'music_muted': any(i['label'] == 'music-muted' and i.get('muted') for i in S['inputs']),
                     'game_frame_ms': {'p50': q(.5), 'p90': q(.9), 'p99': q(.99)}, 'screencast_fps': sc,
                     'audio': os.path.exists(os.path.join(dp, 'audio.mka'))})
json.dump({'schema': 1, 'campaign': 'games-dream-catcher-rea 2026-10-21', 'root': 'research/evidence/games-dream-catcher-rea/ (gitignored, private)',
           'removed_session_bodies': len(removed), 'files': files, 'total_bytes': sum(f['bytes'] for f in files), 'sessions': sessions}, open(out, 'w'), indent=0)
print('removed', len(removed), 'files', len(files), 'bytes', sum(f['bytes'] for f in files), 'sessions', len(sessions))
