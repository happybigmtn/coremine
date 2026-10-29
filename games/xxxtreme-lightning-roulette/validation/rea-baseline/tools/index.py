#!/usr/bin/env python3
"""Sanitized evidence index and reference-resource hash list.

index.py EVIDENCE_DIR OUT_INDEX_JSON OUT_RESOURCES_JSON
- evidence-index.json: every retained capture file (relative path, bytes, SHA-256) except private
  files (*.private.*: game traffic and entry URLs carrying demo session identifiers), which are
  listed by count only; plus one row per timed session (device, speed, rounds, frame-time quality).
- reference-resources.json: SHA-256 of every response the reference loaded during this campaign's
  launches (URL origin and path only), classed reference / third-party / empty / session, in the
  format scripts/check-reference-assets reads. Session responses (config, setup, start, style, log)
  carry demo tokens: no hash is kept for them.
"""
import json, os, sys, hashlib, glob
ev, out_idx, out_res = sys.argv[1:4]
files, private = [], 0
for root, _, fs in os.walk(ev, followlinks=False):
    for f in sorted(fs):
        p = os.path.join(root, f); rel = os.path.relpath(p, ev)
        if '.private.' in f: private += 1; continue
        h = hashlib.sha256(open(p, 'rb').read()).hexdigest()
        files.append({'path': rel, 'bytes': os.path.getsize(p), 'sha256': h})
files.sort(key=lambda x: x['path'])
sessions = []
for s in sorted(glob.glob(os.path.join(ev, '*', 'session.json'))):
    d = json.load(open(s)); ft = d.get('frameTimes') or []
    import statistics
    dt = [b - a for a, b in zip(ft, ft[1:]) if 0 < b - a < 1000]
    q = sorted(dt)
    sessions.append({'session': os.path.basename(os.path.dirname(s)), 'device': d['device'], 'speed': d['speed'], 'rounds': len(d['rounds']), 'errors': sum(1 for r in d['rounds'] if r.get('error')),
                     'game_frame_ms': {'p50': round(q[len(q) // 2], 2), 'p95': round(q[int(len(q) * .95)], 2)} if q else None})
json.dump({'schema': 1, 'evidence_dir': 'research/evidence/games-xxxtreme-lightning-roulette-rea/ (gitignored; canonical checkout /home/r/Projects/edge)', 'private_files_not_hashed': private,
           'files': len(files), 'bytes': sum(f['bytes'] for f in files), 'sessions': sessions, 'entries': files}, open(out_idx, 'w'), indent=0)
SESSION = ('/config', '/setup', '/start', '/style', '/log', '/logout', '/entry', '/mobile-game/', 'complianz/v1/track', 'complianz/v1/banner')
REF = ('evolution.com', 'evo-games.com', 'egcdn.com', 'evolutiongaming.com', 'egcvi.com')
by = {}
for L in glob.glob(os.path.join(ev, '*', 'launch-*.json')):
    for r in json.load(open(L)).get('responses', []):
        u = r['url']
        if any(u.endswith(x) or x in u for x in SESSION): cls = 'session'
        elif not r.get('sha256') or not r.get('size'): cls = 'empty'
        elif any(o in u.split('/')[2] if '//' in u else False for o in REF): cls = 'reference'
        else: cls = 'third-party'
        key = r.get('sha256') if cls in ('reference', 'third-party') else cls + ':' + u
        e = by.setdefault(key, {'sha256': r.get('sha256') if cls in ('reference', 'third-party') else None, 'bytes': r.get('size') or 0, 'mime': r.get('mime'), 'class': cls, 'urls': []})
        if u not in e['urls']: e['urls'].append(u)
res = sorted(by.values(), key=lambda e: (e['class'], e['urls'][0]))
json.dump({'schema': 1, 'campaign': 'games-local XXXtreme Lightning Roulette REA deconstruction, 2026-10-21', 'note': 'URLs keep origin and path only; session responses carry demo tokens and keep no hash',
           'resources': res}, open(out_res, 'w'), indent=0)
print(len(files), 'files', private, 'private;', len(sessions), 'sessions;', {c: sum(1 for e in res if e['class'] == c) for c in ('reference', 'third-party', 'empty', 'session')})
