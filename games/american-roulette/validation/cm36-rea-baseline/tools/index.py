"""CM-36 sanitized evidence index. Usage: index.py EVIDENCE_DIR OUT.json
Hashes every retained file under EVIDENCE_DIR (sha256, bytes) and describes each capture session from its
own session.json / frames.json / launch log. Withheld: files named *.private.* (the demo entry URL, which
carries a demo balance token) are listed by count only, never by content or hash, and no URL query string
is written anywhere in the index."""
import hashlib
import json
import os
import sys

ROOT, OUT = sys.argv[1].rstrip('/'), sys.argv[2]


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def kind(rel):
    b = os.path.basename(rel)
    if b == 'screencast.mkv': return 'screencast-60fps-h264'
    if b == 'headful.mkv': return 'headful-x11grab-60fps-h264+flac-audio'
    if b == 'audio.mka': return 'null-sink-audio-flac'
    if b == 'frames.json': return 'screencast-frame-timestamps'
    if b == 'session.json': return 'inputs+dom-observer+raf-frame-times'
    if b == 'wheel-blobs.json': return 'derived-wheel-blobs'
    if b == 'camera-energy.npy': return 'derived-camera-energy'
    if b.endswith('.png') or b.endswith('.jpg'): return 'still'
    if rel.startswith('tools/'): return 'tool-source'
    if rel.startswith('analysis/'): return 'analysis'
    if '/bodies/' in rel: return 'captured-response-body (private, proprietary)'
    if rel.startswith('raw/bundle-app/'): return 'captured-game-bundle (private, proprietary)'
    if b.endswith('.log'): return 'log'
    if b.startswith('launch-') and b.endswith('.json'): return 'launch-log'
    return 'other'


files = []
withheld = 0
for dp, dn, fn in os.walk(ROOT):
    dn.sort()
    for f in sorted(fn):
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, ROOT)
        if '.private.' in f:
            withheld += 1
            continue
        if '__pycache__' in rel:
            continue
        files.append({'path': rel, 'bytes': os.path.getsize(p), 'sha256': sha(p), 'kind': kind(rel)})

sessions = []
for name in (sorted(os.listdir(os.path.join(ROOT, 'raw'))) if os.path.isdir(os.path.join(ROOT, 'raw')) else []):
    d = os.path.join(ROOT, 'raw', name)
    for dd in ([d] + [os.path.join(d, x) for x in sorted(os.listdir(d))] if os.path.isdir(d) else []):
        sp = os.path.join(dd, 'session.json')
        if not os.path.exists(sp):
            continue
        S = json.load(open(sp))
        ins = S['inputs']
        rounds = S['rounds']
        ft = S.get('frameTimes') or []
        dts = sorted(ft[i + 1] - ft[i] for i in range(len(ft) - 1))
        rec = {'session': os.path.relpath(dd, os.path.join(ROOT, 'raw')), 'device': S['device'], 'speed_requested': S['speed'],
               'speed_observed': next((i.get('speedIcon') for i in ins if i['label'] == 'speed-set'), None),
               'layout_variant': next((i.get('variant') for i in ins if i['label'] == 'layout'), None),
               'music_muted': next((i.get('muted') for i in ins if i['label'] == 'music-muted'), None),
               'rounds_attempted': len(rounds), 'rounds_ok': sum(1 for r in rounds if not r.get('error')),
               'errors': [r.get('error') for r in rounds if r.get('error')],
               'first_input_epoch_ms': round(ins[0]['t']) if ins else None, 'last_input_epoch_ms': round(ins[-1]['t']) if ins else None,
               'inputs': len(ins), 'observer_changes': len(S['obsLog']),
               'raf': {'frames': len(ft), 'p50_ms': round(dts[len(dts) // 2], 2), 'p95_ms': round(dts[int(len(dts) * .95)], 2),
                       'p99_ms': round(dts[int(len(dts) * .99)], 2)} if dts else None}
        fp = os.path.join(dd, 'frames.json')
        if os.path.exists(fp):
            fr = json.load(open(fp))
            t = [x['ts'] for x in fr]
            d2 = sorted(t[i + 1] - t[i] for i in range(len(t) - 1))
            rec['screencast'] = {'frames': len(t), 'mean_fps': round((len(t) - 1) / ((t[-1] - t[0]) / 1000), 2),
                                 'p50_ms': round(d2[len(d2) // 2], 2), 'p95_ms': round(d2[int(len(d2) * .95)], 2),
                                 'css_size': [fr[0].get('w'), fr[0].get('h')]}
        sessions.append(rec)

json.dump({'schema_version': 1, 'campaign': 'CM-36 REA baseline completion (motion, timing, sound)',
           'evidence_root': 'research/evidence/american-roulette/cm36-20261020 (gitignored)',
           'withheld_private_files': withheld, 'sessions': sessions, 'files': files}, open(OUT, 'w'), indent=1)
print(len(files), 'files', sum(f['bytes'] for f in files) / 1e9, 'GB', len(sessions), 'sessions')
