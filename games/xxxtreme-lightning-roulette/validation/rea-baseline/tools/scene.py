#!/usr/bin/env python3
"""Summarise the reference's captured .babylon scene descriptors (adapted from scripts/ar-lookdev/scene.py).

python3 scene.py BODIES_DIR AR_RESOURCES_JSON OUT.json
Writes only parameters (names, transforms, PBR scalars and colours, lights, cameras), never geometry,
textures or other asset bytes. Each descriptor is marked shared-with-American-Roulette when its SHA-256
equals a resource in CM-40's reference-resources.json.
"""
import json, sys, os, hashlib
bodies, ar_res, out = sys.argv[1:4]
ar = json.load(open(ar_res)); ar_hashes = {r['sha256']: r['urls'][0] for r in ar['resources'] if r.get('sha256')}
SKIP_MAT = {'id', 'name', 'customType', 'tags'}
def scalarish(v):
    return isinstance(v, (int, float, str, bool)) or v is None or (isinstance(v, list) and len(v) <= 4 and all(isinstance(x, (int, float)) for x in v))
def tex(t):
    return {k: t.get(k) for k in ('name', 'level', 'coordinatesIndex', 'uScale', 'vScale', 'hasAlpha') if k in t} if isinstance(t, dict) else t
res = []
for f in sorted(os.listdir(bodies)):
    if not f.endswith('.babylon'): continue
    raw = open(os.path.join(bodies, f), 'rb').read(); h = hashlib.sha256(raw).hexdigest(); d = json.loads(raw)
    e = {'file': f.split('-', 1)[1], 'sha256': h, 'bytes': len(raw), 'shared_with_american_roulette': ar_hashes.get(h), 'scene': {k: d[k] for k in ('clearColor', 'ambientColor', 'environmentIntensity', 'fogMode', 'autoClear') if k in d},
         'cameras': [{k: v for k, v in c.items() if scalarish(v)} for c in d.get('cameras') or []], 'lights': [{k: v for k, v in l.items() if scalarish(v)} for l in d.get('lights') or []], 'materials': [], 'meshes': []}
    for m in d.get('materials') or []:
        mm = {'name': m.get('name'), 'customType': m.get('customType')}
        for k, v in m.items():
            if k in SKIP_MAT: continue
            if k.lower().endswith('texture'): mm[k] = tex(v)
            elif scalarish(v): mm[k] = v
        e['materials'].append(mm)
    for m in d.get('meshes') or []:
        e['meshes'].append({k: m.get(k) for k in ('name', 'parentId', 'materialId', 'position', 'rotation', 'scaling', 'isVisible', 'isEnabled') if k in m} | {'instances': len(m.get('instances') or []), 'vertices': (len(m['positions']) // 3) if isinstance(m.get('positions'), list) else None})
    res.append(e)
json.dump(res, open(out, 'w'), indent=1)
for e in res: print(e['file'], e['bytes'], 'shared' if e['shared_with_american_roulette'] else 'XXXTREME-ONLY', len(e['meshes']), 'meshes', len(e['materials']), 'mats', len(e['lights']), 'lights', len(e['cameras']), 'cams')
