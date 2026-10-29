#!/usr/bin/env python3
"""resources.py OUT.json LAUNCH_JSON... -- sanitized hash list of every resource the reference loaded (CM-40 format).

class: 'reference' (served by the reference's own origins: evolution.com, evo-games.com, egcdn.com,
evolutiongaming.com), 'third-party' (other origins), 'session' (launch/session endpoints: no hash, no body kept,
because their bodies carry the demo token), 'empty' (zero-byte bodies). URLs keep origin and path only."""
import json, sys, re
SESSION = re.compile(r'/(start|setup|config|log|logout|entry|style|banner|track|api/[^/]+)$|wp-json/')
REF = re.compile(r'https://([a-z0-9.-]+\.)?(evolution\.com|evo-games\.com|egcdn\.com|evolutiongaming\.com|egcvi\.com)/')
by = {}
for f in sys.argv[2:]:
    for r in json.load(open(f))['responses']:
        u = r['url']
        if SESSION.search(u):
            key = 'session:' + u; by.setdefault(key, {'sha256': None, 'bytes': None, 'mime': r.get('mime'), 'class': 'session', 'urls': [u]}); continue
        h = r.get('sha256')
        if not h: continue
        cls = 'empty' if r.get('size') == 0 else ('reference' if REF.match(u) else 'third-party')
        e = by.setdefault(h, {'sha256': h, 'bytes': r.get('size'), 'mime': r.get('mime'), 'class': cls, 'urls': []})
        if u not in e['urls']: e['urls'].append(u)
res = sorted(by.values(), key=lambda e: (e['class'], (e['urls'][0])))
json.dump({'schema': 1, 'campaign': 'games-dream-catcher-rea 2026-10-21', 'note': 'SHA-256 of every response the Dream Catcher reference loaded in this campaign (URLs without query). Session endpoints are listed without hash or body. Used by scripts/check-reference-assets --index.', 'resources': res}, open(sys.argv[1], 'w'), indent=1)
import collections; print(collections.Counter(e['class'] for e in res))
