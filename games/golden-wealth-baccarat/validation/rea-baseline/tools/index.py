"""index.py EVIDENCE_DIR OUTDIR -- sanitized index of the private (gitignored) captures:
  OUTDIR/evidence-index.json        every retained file (relative path, bytes, sha256, kind) and every timed session
                                    (device, rounds, errors, game rAF and screencast frame-interval percentiles)
  OUTDIR/reference-resources.json   sha256 of every reference resource the game loaded (URL without query, mime,
                                    bytes), for the product-tree asset scan; session responses (launch, setup,
                                    config, log) are listed without hashes and their bodies are never kept
No URL query, demo token, signature or session id is written.
Each hashed resource row carries `urls: [url]`, the list scripts/check-reference-assets reports a match by.
  index.py --resources-from INDEX OUTDIR   rebuild reference-resources.json from an existing index's rows (when
                                           the private network records are not on this host)"""
import json, os, sys, hashlib, statistics as S
REFERENCE_HOSTS = ('evo-games.com', 'egcdn.com', 'evolution.com', 'evolutiongaming.com', 'egcvi.com')
NOTE = 'reference assets, never to ship; scan the product tree with scripts/check-reference-assets --index <this file>'


def resource_rows(records):
    """Rows for reference-resources.json from network records ({url, mime, size, sha256 | session})."""
    res = {}
    for r in records:
        k = r['url']
        if r.get('session'): res.setdefault(k, {'urls': [k], 'class': 'session', 'session_response': True, 'mime': r.get('mime')}); continue
        if r.get('sha256'):
            cls = 'reference' if any(h in k for h in REFERENCE_HOSTS) else 'third-party'
            res[k] = {'urls': [k], 'class': cls, 'mime': r.get('mime'), 'bytes': r.get('size'), 'sha256': r['sha256']}
    return sorted(res.values(), key=lambda x: x['urls'][0])


def resources_doc(rows):
    return {'count': len(rows), 'hashed': sum(1 for r in rows if r.get('sha256')), 'note': NOTE, 'resources': rows}


def records_of(index_rows):
    """Network-record form of existing index rows (either the old url/reference_url shape or the urls shape)."""
    out = []
    for r in index_rows:
        url = (r.get('urls') or [r.get('url')])[0]
        if r.get('session_response'): out.append({'url': url, 'session': True, 'mime': r.get('mime')})
        else: out.append({'url': url, 'mime': r.get('mime'), 'size': r.get('bytes'), 'sha256': r.get('sha256')})
    return out


def write_resources(rows, out):
    json.dump(resources_doc(rows), open(os.path.join(out, 'reference-resources.json'), 'w'), indent=1)


def main(ev, out):
    def sha(p):
        h = hashlib.sha256()
        with open(p, 'rb') as f:
            for b in iter(lambda: f.read(1 << 20), b''): h.update(b)
        return h.hexdigest()
    def kind(n):
        for k, v in [('screencast.mkv', 'screencast-h264'), ('audio.mka', 'null-sink-audio-flac'), ('frames.json', 'screencast-frame-times'),
                     ('session.json', 'session-inputs-dom-observer-websocket'), ('signals.json', 'pixel-signals'), ('surf.jsonl', 'surface-steps'),
                     ('network.json', 'network-record'), ('.png', 'still'), ('.jpg', 'still'), ('.babylon', 'reference-scene-descriptor'),
                     ('.js', 'reference-script'), ('.css', 'reference-style'), ('.log', 'driver-log')]:
            if n.endswith(k): return v
        return 'other'
    files = []
    for root, _, fs in os.walk(ev):
        for f in sorted(fs):
            p = os.path.join(root, f); rel = os.path.relpath(p, ev)
            if f.endswith('.private.txt'): continue
            files.append({'path': rel, 'bytes': os.path.getsize(p), 'sha256': sha(p), 'kind': kind(f)})
    files.sort(key=lambda x: x['path'])
    def pct(v, q): v = sorted(v); return round(v[min(len(v) - 1, int(q * (len(v) - 1)))], 1) if v else None
    sessions = []
    raw = os.path.join(ev, 'raw')
    for d in sorted(os.listdir(raw)):
        sp = os.path.join(raw, d, 'session.json')
        if not os.path.exists(sp): continue
        s = json.load(open(sp)); ft = s.get('frameTimes') or []
        dt = [b - a for a, b in zip(ft, ft[1:]) if 0 < b - a < 1000]
        fr = []
        fp = os.path.join(raw, d, 'frames.json')
        if os.path.exists(fp):
            ts = [x['ts'] for x in json.load(open(fp))]; fr = [b - a for a, b in zip(ts, ts[1:]) if 0 < b - a < 1000]
        sessions.append({'session': d, 'device': s['device'], 'rounds': len(s['rounds']), 'errors': sum(1 for r in s['rounds'] if r.get('error')),
                         'music_muted': any(i.get('label') == 'music-muted' and i.get('muted') for i in s['inputs']),
                         'game_raf_ms': {'p50': pct(dt, .5), 'p90': pct(dt, .9), 'p99': pct(dt, .99)},
                         'screencast_ms': {'p50': pct(fr, .5), 'p90': pct(fr, .9)} if fr else None})
    manifest = hashlib.sha256('\n'.join(f"{x['sha256']}  {x['path']}" for x in files).encode()).hexdigest()
    json.dump({'evidence_dir': 'research/evidence/games-golden-wealth-baccarat-rea (gitignored; copies in the games-local and canonical checkouts)',
               'files': len(files), 'bytes': sum(x['bytes'] for x in files), 'manifest_sha256': manifest,
               'sessions': sessions, 'index': files}, open(os.path.join(out, 'evidence-index.json'), 'w'), indent=1)
    records = []
    for d in ('netcap-desktop', 'netcap-desktop2', 'netcap-desktop3'):
        p = os.path.join(raw, d, 'network.json')
        if os.path.exists(p): records += json.load(open(p))
    rows = resource_rows(records); write_resources(rows, out)
    print('files', len(files), 'manifest', manifest[:12], 'sessions', len(sessions), 'resources', len(rows))


if __name__ == '__main__':
    a = sys.argv[1:]
    if a[:1] == ['--resources-from']:
        rows = resource_rows(records_of(json.load(open(a[1]))['resources'])); write_resources(rows, os.path.abspath(a[2]))
        print('resources', len(rows))
    else:
        main(*[os.path.abspath(x) for x in a[:2]])
