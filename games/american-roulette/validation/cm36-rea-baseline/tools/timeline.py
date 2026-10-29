"""Print a session's DOM timeline relative to each SPIN input (threshold crossings only).
Usage: timeline.py session.json [round]"""
import json, sys
d = json.load(open(sys.argv[1]))
only = int(sys.argv[2]) if len(sys.argv) > 2 else None
spins = [i['t'] for i in d['inputs'] if i['label'] == 'spin']
ins = d['inputs']
prev = {}
cur_round = 0
for t, k, v in d['obsLog']:
    while cur_round < len(spins) and t >= spins[cur_round] - 2500:
        cur_round += 1
    r = cur_round
    show = only is None or r == only
    sp = spins[r - 1] if r else spins[0]
    pv = prev.get(k)
    prev[k] = v
    if not show:
        continue
    if k == 'roles':
        a = set((pv or '').split(',')) - {''}; b = set(v.split(',')) - {''}
        print(r, round(t - sp), 'roles +', sorted(b - a), '-', sorted(a - b)); continue
    if k.startswith('op:'):
        op = float(v.split('@')[0]) if v else None
        po = float(pv.split('@')[0]) if pv else None
        if op is None or po is None or op in (0.0, 1.0) or po in (0.0, 1.0):
            print(r, round(t - sp), k, v)
        continue
    print(r, round(t - sp), k, str(v)[:100])
for i in ins:
    r = sum(1 for s in spins if s - 2500 <= i['t'])
    if only is None or r == only:
        print(r, round(i['t'] - (spins[r - 1] if r else spins[0])), 'INPUT', i['label'])
