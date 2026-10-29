#!/usr/bin/env python3
"""sound_cues.py ecasOptions.json OUT.json -- the reference's sound cue list as measurements: for every audio event,
its actions (play / stop / envelope), each played buffer's bus, gain, initial delay, loop and duration (atlas sample
count at 48 kHz). Records names and timings only; no audio is copied."""
import json, sys
d = json.load(open(sys.argv[1])); sc = d['soundConfig']
atlas = {}
for pkg, rows in d['atlas'].items():
    for row in rows: atlas[row[0]] = {'package': pkg, 'samples': row[2], 'seconds': round(row[2] / 48000, 3)}
def buf_info(name):
    b = sc['buffers'].get(name) or {}
    src = b.get('sourceName', name)
    return {k: v for k, v in {'buffer': name, 'source': src, 'bus': b.get('destinationName'), 'gain': b.get('gain'), 'loop': b.get('loop'), 'stealer': b.get('stealerName'), 'duration_s': (atlas.get(src) or {}).get('seconds'), 'package': (atlas.get(src) or {}).get('package')}.items() if v is not None}
def cont_info(name):
    c = (sc.get('containers') or {}).get(name)
    return {'container': name, 'definition': c}
out = {'source': 'ecasOptions.json', 'meta': {k: d['meta'].get(k) for k in ('game', 'version', 'created')}, 'buses': sc.get('buses'), 'events': []}
for ev in d['eventConfig']:
    acts = []
    for a in ev['actions']:
        for arg in a.get('args', [{}]):
            x = {'type': a['type']}
            for k in ('name', 'busId', 'gain', 'initialDelay', 'fadeOut', 'fadeIn', 'event', 'packageName', 'paramId', 'curve', 'points'):
                if k in arg: x[k] = arg[k]
            if a['type'] == 'bufferPlay' and 'name' in arg: x['buffer'] = buf_info(arg['name'])
            if a['type'] == 'containerPlay' and 'name' in arg: x['container'] = cont_info(arg['name'])
            acts.append(x)
    out['events'].append({'id': ev['id'], 'actions': acts})
json.dump(out, open(sys.argv[2], 'w'), indent=1)
for e in out['events']:
    plays = [(a['buffer']['source'], a['buffer'].get('duration_s'), a['buffer'].get('bus'), a.get('initialDelay')) for a in e['actions'] if 'buffer' in a]
    if plays or any(a['type'] == 'containerPlay' for a in e['actions']): print(e['id'], plays, [a.get('container', {}).get('container') for a in e['actions'] if a['type'] == 'containerPlay'])
