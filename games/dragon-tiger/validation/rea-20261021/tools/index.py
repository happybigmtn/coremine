"""Sanitized evidence index for the Dragon Tiger REA campaign, plus the reference-resource hash list
that scripts/check-reference-assets reads (--index). Run after the captures.
Writes ../evidence-index.json and ../reference-resources.json. The captures stay private and gitignored
under research/evidence/games-dragon-tiger-rea/; launch API bodies carrying the demo token were deleted.
Usage: python index.py EVIDENCE_DIR"""
import hashlib, json, os, sys, subprocess
E = sys.argv[1]; HERE = os.path.dirname(os.path.abspath(__file__)); OUT = os.path.dirname(HERE)
sha = lambda p: hashlib.sha256(open(p, 'rb').read()).hexdigest()
files = []
for dp, dn, fn in os.walk(E):
    dn.sort()
    for f in sorted(fn):
        p = os.path.join(dp, f); rel = os.path.relpath(p, E)
        if '.private' in f: files.append({'path': rel, 'private': True}); continue
        files.append({'path': rel, 'bytes': os.path.getsize(p), 'sha256': sha(p)})
sessions = []
raw = os.path.join(E, 'raw')
for s in sorted(os.listdir(raw)):
    sj = os.path.join(raw, s, 'session.json')
    if not os.path.exists(sj): continue
    d = json.load(open(sj)); ft = d.get('frameTimes') or []
    import statistics
    dts = [b - a for a, b in zip(ft, ft[1:])]
    rec = {'session': s, 'device': d.get('device'), 'rounds': len(d.get('rounds', [])), 'errors': sum(1 for r in d.get('rounds', []) if r.get('error')),
           'steps': len(d.get('steps', [])) or None,
           'game_raf_ms': {'median': round(statistics.median(dts), 2), 'p95': round(sorted(dts)[int(.95 * len(dts))], 2)} if len(dts) > 20 else None,
           'has_audio': os.path.exists(os.path.join(raw, s, 'audio.mka')), 'has_screencast': os.path.exists(os.path.join(raw, s, 'screencast.mkv'))}
    fj = os.path.join(raw, s, 'frames.json')
    if os.path.exists(fj):
        fr = [x['ts'] for x in json.load(open(fj))]; fd = [b - a for a, b in zip(fr, fr[1:])]
        if fd: rec['screencast_ms'] = {'frames': len(fr), 'median': round(statistics.median(fd), 1), 'p95': round(sorted(fd)[int(.95 * len(fd))], 1)}
    sessions.append(rec)
idx = {'schema_version': 1, 'campaign': 'games-dragon-tiger-rea', 'date': '2026-10-21', 'reference': 'https://games.evolution.com/first-person/first-person-dragon-tiger/',
       'reference_build': {'game_bundle': 'rngdragont.regular.55b12ce5.js', 'build_meta': 'Build Version: 6.20261021.73044.66655-5c35a8aa46-r2 at 2026-10-21 07:45:40 UTC'},
       'rea': {'package': 'rea-agents 6.5.0', 'catalog_combined_sha256': '405725e736ec8dc8483435b970acbf20f9f26b9f1fd25203b992f5ab4cd2a4f4', 'tools_sha256': '805433f17bb4f709558ff20c04f96fe561fca2938fd0f459b1f8cc0f6b438ded',
               'evidence': {'analyze_javascript_application(rngdragont.regular.55b12ce5.js)': 'ev_9fe7db0fc616be9ec4ac2580c87b1e72d29744d4e39dce8a2c83391381eddc9f', 'summary_view': 'ev_038693d145096f8a1ea5e5096ef7ad374e25310e4c01eda2945b6fa3d9d58b76'},
               'note': 'analyze_web_bundle refused the cross-origin game iframe target (target_not_allowed); the bundle was captured from the live frame and analysed statically'},
       'browser': {'chromium': subprocess.run(['chromium', '--version'], capture_output=True, text=True).stdout.strip(), 'mode': 'headless=new, ANGLE Vulkan, NVIDIA GeForce RTX 3080 (gpu.mjs)',
                   'audio': 'per-browser private PulseAudio null sinks (dtrea_sink, dtrea_sink_9588) via PULSE_SINK; no move-sink-input'},
       'privacy': 'no demo token or entry URL is stored: launch API bodies (start, setup) were deleted at capture; a scan for balance_id/token/session strings found none',
       'sessions': sessions, 'files': files}
json.dump(idx, open(os.path.join(OUT, 'evidence-index.json'), 'w'), indent=1)
res = []
for f in files:
    p = f['path']
    if f.get('private') or not (p.startswith('bundle/') or p.startswith('sounds/')) or p.endswith(('.wav', 'SHA256SUMS', 'urls.txt', 'sources.txt')): continue
    res.append({'path': p, 'sha256': f['sha256'], 'bytes': f['bytes'], 'class': 'reference'})
for f in files:
    if f['path'].startswith('raw/launch-desktop/bodies/'):
        res.append({'path': f['path'], 'sha256': f['sha256'], 'bytes': f['bytes'], 'class': 'reference' if 'egcdn' in f['path'] or 'evolution' in f['path'] else 'third-party'})
json.dump({'schema_version': 1, 'campaign': 'games-dragon-tiger-rea', 'note': 'SHA-256 of every reference resource body this campaign kept (game bundle, chunks, scene descriptors, sound config and sound sources, product-page assets); classes as in research/american-roulette-lookdev/reference-resources.json',
           'resources': res}, open(os.path.join(OUT, 'reference-resources.json'), 'w'), indent=1)
print('files', len(files), 'sessions', len(sessions), 'resources', len(res))
