"""Check the frozen craps cadence bands (standard library only).
Usage: python3 check_cadence.py [cadence-bands.json]   (exit 0 when every check holds)

- the only offered Playback Rate (normal) covers desktop 1440x900 (>= 30 rolls) and phone portrait (>= 20);
- every cue has at least one row on desktop: Commit, HUD out, Camera to roll view, Throw, Dice at rest,
  Result, Credit, Message out, HUD in, Bets open, Camera to betting;
- every row has a tolerance, an anchor and a branch, and min <= p10 <= median <= p90 <= max;
- both camera-move duration rows carry the configured value;
- at least four audio rows exist on desktop;
- the bands record the camera moves cut off by the end of a recording (incomplete_camera_samples), which
  aggregate.py keeps out of every camera end and duration row.
"""
import json, os, sys
path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '..', 'cadence-bands.json')
C = json.load(open(path)); fail = []
if C['playback_rates']['offered'] != ['normal']: fail.append('playback rates changed')
if not isinstance(C.get('incomplete_camera_samples'), list): fail.append('no incomplete_camera_samples record: regenerate with aggregate.py')
P = C['profiles']['normal']
for dev, n in (('desktop', 30), ('portrait', 20)):
    d = P.get(dev)
    if not d: fail.append(f'{dev}: missing'); continue
    if d['rounds'] < n: fail.append(f'{dev}: only {d["rounds"]} rolls')
    for b in d['beats']:
        o = b['observed']
        if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']): fail.append(f'{dev}/{b["beat"]}: unordered {o}')
        for k in ('tolerance_ms', 'anchor', 'branch', 'cue', 'kind'):
            if k not in b: fail.append(f'{dev}/{b["beat"]}: no {k}')
        if b['beat'] in ('cam_out_duration', 'cam_back_duration') and 'configured_ms' not in b: fail.append(f'{dev}/{b["beat"]}: no configured value')
CUES = ['Commit', 'HUD out', 'Camera to roll view', 'Throw', 'Dice at rest', 'Result', 'Credit', 'Message out', 'HUD in', 'Bets open', 'Camera to betting']
have = {b['cue'] for b in P['desktop']['beats']}
for c in CUES:
    if c not in have: fail.append(f'desktop: no row for cue {c}')
if sum(1 for b in P['desktop']['beats'] if b['kind'] == 'audio') < 4: fail.append('desktop: fewer than four audio rows')
for f in fail: print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)
