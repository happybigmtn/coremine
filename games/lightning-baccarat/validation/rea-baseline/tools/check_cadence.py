"""Check the frozen Lightning Baccarat cadence bands (standard library only).
Usage: python3 check_cadence.py [cadence-bands.json] [--rounds rounds.jsonl]   (exit 0 when every check holds)

- the one offered Playback Rate (normal) covers desktop 1440x900 with at least 40 rounds and phone
  portrait 390x844 with at least 20;
- every cue of the round has at least one beat on each of those devices (Sound on desktop only);
- every row has a tolerance, an anchor, a branch and a kind, and min <= p10 <= median <= p90 <= max;
- both camera moves carry their configured value beside the observed one;
- the result and cycle rows are split by table-card count (4, 5, 6);
- with --rounds: every non-audio row's n, min and max equal a fresh admission of rounds.jsonl
  (tools/freeze.py: rejected hands never feed a hand beat or a cardsN/matched branch), and no row
  is missing or extra (LB-CX, Codex d2511838).
"""
import json, os, sys

argv = sys.argv[1:]
rounds_path = None
if '--rounds' in argv:
    i = argv.index('--rounds'); rounds_path = argv[i + 1]; del argv[i:i + 2]
path = argv[0] if argv else os.path.join(os.path.dirname(__file__), '..', '..', 'cadence-bands.json')
C = json.load(open(path))
fail = []
CUES = ['Commit', 'Lightning cards', 'Camera to dealing', 'Deal', 'Reveal', 'Third card', 'Lightning strike', 'Result', 'Credit', 'Collection', 'Camera to table', 'Bets open']
P = C['profiles'].get('normal') or {}
if list(C['profiles']) != ['normal']:
    fail.append(f'profiles {list(C["profiles"])}: the reference offers one rate')
for dev, need in (('desktop', 40), ('portrait', 20)):
    d = P.get(dev)
    if not d:
        fail.append(f'{dev}: missing'); continue
    if d['rounds'] < need: fail.append(f'{dev}: only {d["rounds"]} rounds')
    for b in d['beats']:
        o = b['observed']
        if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']): fail.append(f'{dev}/{b["beat"]}/{b["branch"]}: unordered {o}')
        for k in ('tolerance_ms', 'anchor', 'branch', 'cue', 'kind'):
            if k not in b: fail.append(f'{dev}/{b["beat"]}: no {k}')
        if b['beat'] in ('cam_dealing_duration', 'cam_return_duration') and 'configured' not in b: fail.append(f'{dev}/{b["beat"]}: no configured value')
    cues = {b['cue'] for b in d['beats']}
    for cue in CUES:
        if cue not in cues: fail.append(f'{dev}: no beat for cue {cue}')
    for beat in ('result_banner', 'cycle'):
        br = {b['branch'] for b in d['beats'] if b['beat'] == beat}
        if not {'cards4', 'cards5', 'cards6'} <= br: fail.append(f'{dev}/{beat}: branches {sorted(br)}')
if not any(b['kind'] == 'audio' for b in P.get('desktop', {}).get('beats', [])): fail.append('desktop: no Sound rows')
if rounds_path:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import freeze
    by = {}
    for line in open(rounds_path):
        r = json.loads(line); by.setdefault(r['device'], []).append(r)
    for dev, rows in by.items():
        want = {(b['beat'], b['branch']): b['observed'] for b in freeze.compute(dev, rows)[0]}
        have = {(b['beat'], b['branch']): b['observed'] for b in P.get(dev, {}).get('beats', []) if b['kind'] != 'audio'}
        for k in sorted(set(want) | set(have)):
            w, h = want.get(k), have.get(k)
            if w is None or h is None:
                fail.append(f'{dev}/{k[0]}/{k[1]}: {"extra" if w is None else "missing"} against the admitted rounds'); continue
            if any(w[x] != h[x] for x in ('n', 'min', 'max')):
                fail.append(f'{dev}/{k[0]}/{k[1]}: n/min/max {h["n"]}/{h["min"]}/{h["max"]} != admitted {w["n"]}/{w["min"]}/{w["max"]}')
for f in fail: print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)
