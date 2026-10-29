"""Build the sanitized indexes for the Lightning Baccarat REA campaign.

Usage: index.py EVIDENCE_DIR OUT_EVIDENCE_INDEX.json OUT_REFERENCE_RESOURCES.json

- Deletes captured bodies of session responses (launch API, showcase config/setup/style/log/entry):
  they carry the demo session and balance token, so no session response is kept or hashed.
- reference-resources: SHA-256 of every other response the reference loaded (URL origin and path
  only), classed 'reference' (Evolution origins), 'third-party' (public CDNs) or 'empty', in the
  format scripts/check-reference-assets reads.
- evidence-index: every retained private file (path relative to EVIDENCE_DIR, bytes, SHA-256);
  *.private.* files are counted, never listed or hashed. Per session: device, rounds and the
  game's own rAF frame-interval percentiles.
"""
import glob, hashlib, json, os, sys

SESSION = ('/wp-json/games/v1/start', 'showcase.evo-games.com/config', 'showcase.evo-games.com/setup', 'showcase.evo-games.com/style',
           'showcase.evo-games.com/log', 'showcase.evo-games.com/entry', 'showcase.evo-games.com/logout', 'everest-snapshot-api')
REF_ORIGINS = ('evolution.com', 'evo-games.com', 'egcdn.com', 'evolutiongaming.com', 'egcvi.com')


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''): h.update(b)
    return h.hexdigest()


def main(ev, out_idx, out_ref):
    res = {}
    for lj in glob.glob(f'{ev}/raw/**/launch-*.json', recursive=True):
        d = json.load(open(lj))
        bdir = os.path.join(os.path.dirname(lj), 'bodies')
        for r in d.get('responses', []):
            u = r['url']
            if any(s in u for s in SESSION) or u.endswith('/frontend/evo/r2/'):
                if r.get('body') and os.path.exists(os.path.join(bdir, r['body'])): os.remove(os.path.join(bdir, r['body']))
                continue
            if not r.get('sha256') or u.startswith('null') or u.startswith('data:'): continue
            cls = 'empty' if r.get('size', 0) == 0 else 'reference' if any(o in u.split('/')[2] for o in REF_ORIGINS) else 'third-party'
            e = res.setdefault(r['sha256'], {'sha256': r['sha256'], 'bytes': r.get('size', 0), 'mime': r.get('mime'), 'class': cls, 'urls': []})
            if u not in e['urls']: e['urls'].append(u)
    json.dump({'schema': 1, 'campaign': 'games-lightning-baccarat-rea-20261021', 'note': 'SHA-256 of every non-session response the reference loaded across this campaign\'s network-recorded launch. URLs keep origin and path only. Session responses (launch API, showcase config/setup/style/log/entry) were deleted and are not hashed. Bodies stay in the private evidence store (research/evidence/, gitignored).',
               'resources': sorted(res.values(), key=lambda r: (r['class'], r['urls'][0]))}, open(out_ref, 'w'), indent=1)
    files = []; private = 0
    for p in sorted(glob.glob(f'{ev}/**/*', recursive=True)):
        if not os.path.isfile(p): continue
        if '.private.' in os.path.basename(p): private += 1; continue
        files.append({'path': os.path.relpath(p, ev), 'bytes': os.path.getsize(p), 'sha256': sha(p)})
    sessions = []
    for sj in sorted(glob.glob(f'{ev}/raw/*/session.json')):
        d = json.load(open(sj))
        ft = sorted(b - a for a, b in zip(d.get('frameTimes', []), d.get('frameTimes', [])[1:]) if 0 < b - a < 2000)
        q = lambda p: round(ft[min(len(ft) - 1, int(p * len(ft)))], 1) if ft else None
        sessions.append({'session': os.path.basename(os.path.dirname(sj)), 'device': d.get('device'), 'rounds': len(d.get('rounds', [])),
                         'errors': sum(1 for r in d.get('rounds', []) if r.get('error')), 'raf_ms': {'p50': q(.5), 'p90': q(.9), 'p99': q(.99)}})
    json.dump({'schema': 1, 'root': 'research/evidence/games-lightning-baccarat-rea (gitignored)', 'private_files_counted_not_listed': private,
               'sessions': sessions, 'files': files}, open(out_idx, 'w'), indent=1)
    print('resources', len(res), 'files', len(files), 'private', private, 'sessions', len(sessions))


if __name__ == '__main__':
    main(*sys.argv[1:4])
