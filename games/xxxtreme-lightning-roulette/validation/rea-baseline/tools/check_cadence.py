"""Check the frozen XXXtreme cadence bands (standard library only).
Usage: python3 check_cadence.py [cadence-bands.json]   (exit 0 when every check holds)
- both Playback Rates the reference offers (normal, fast) cover desktop 1440x900 (>= 20 rounds) and phone
  portrait 390x844 (>= 16 rounds);
- every row has cue, beat, anchor, branch, kind and tolerance, and min <= p10 <= median <= p90 <= max;
- on desktop each lightning branch (base, chain, double) has its own result row, and the tombstone rise
  is measured per branch;
- camera-move duration rows carry their configured value; the configured lightning timeline is present.
"""
import json, os, sys
path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '..', 'cadence-bands.json')
C = json.load(open(path)); fail = []
need = {'desktop': 20, 'portrait': 16}
for sp in ('normal', 'fast'):
    P = C['profiles'].get(sp) or {}
    for dev, n in need.items():
        d = P.get(dev)
        if not d: fail.append(f'{sp}/{dev}: missing'); continue
        if d['rounds'] < n: fail.append(f'{sp}/{dev}: {d["rounds"]} rounds < {n}')
        for b in d['beats']:
            o = b['observed']
            if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']): fail.append(f'{sp}/{dev}/{b["beat"]}: unordered {o}')
            for k in ('cue', 'beat', 'anchor', 'branch', 'kind', 'tolerance_ms'):
                if k not in b: fail.append(f'{sp}/{dev}/{b.get("beat")}: no {k}')
            if b['beat'].startswith('cam_') and b['beat'].endswith('_duration') and 'configured' not in b: fail.append(f'{sp}/{dev}/{b["beat"]}: no configured value')
    dk = (P.get('desktop') or {}).get('beats', [])
    for br in ('base', 'chain', 'double'):
        if not any(b['beat'] == 'result' and b['branch'] == br for b in dk): fail.append(f'{sp}/desktop: no result row for {br}')
        if not any(b['beat'] == 'tombstones_rise_start' and b['branch'] == br for b in dk): fail.append(f'{sp}/desktop: no tombstone row for {br}')
if 'xxxtreme_lightning_timeline_ms' not in C.get('configured', {}): fail.append('configured lightning timeline missing')
for f in fail: print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures'); sys.exit(1 if fail else 0)
