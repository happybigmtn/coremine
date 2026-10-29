"""Check derived/lightning-history.json for internal consistency (standard library only).
Usage: python3 check_history.py [lightning-history.json] [rounds.jsonl]   (exit 0 when every check holds)
- every lightning selection carries exactly one base-value sample: the undoubled yellow and chain
  histograms plus the doubled numbers' first components equal the selection totals;
- the undoubled histograms are labelled conditional and their counts equal selections minus doubles;
- the doubled first components agree with the double-strike component table;
- in the captured rounds (rounds.jsonl) luckyNumbers carries a doubled number's SUMMED multiplier, and
  at least one doubled number is a red-chain target (so a yellow/chain split must not drop doubles).
"""
import json, os, sys
here = os.path.dirname(__file__)
hpath = sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, '..', 'derived', 'lightning-history.json')
rpath = sys.argv[2] if len(sys.argv) > 2 else os.path.join(here, '..', 'derived', 'rounds.jsonl')
H = json.load(open(hpath)); fail = []
def tot(d): return sum(d.values())
def weighted(d): return sum(int(k) * v for k, v in d.items())

yellow_sel = weighted(H['yellow_count'])
chain_sel = weighted(H['chain_numbers_count'])
doubles = weighted(H['double_strike_count'])
all_sel = weighted(H['lucky_total_count'])
if yellow_sel + chain_sel != all_sel: fail.append(f'yellow {yellow_sel} + chain {chain_sel} != lucky total {all_sel}')

for key in ('yellow_multipliers', 'chain_multipliers'):
    if key in H: fail.append(f'{key} is unlabelled; it omits doubled selections (use {key}_undoubled)')
yu = H.get('yellow_multipliers_undoubled') or {}; cu = H.get('chain_multipliers_undoubled') or {}
first = H.get('double_first_components') or {}
if tot(first) != doubles: fail.append(f'double_first_components has {tot(first)} samples, double strikes {doubles}')
comp = {}
for k, v in H['double_strike_components'].items():
    a = k.split('+')[0]; comp[a] = comp.get(a, 0) + v
if comp != {k: v for k, v in first.items() if v}: fail.append(f'double_first_components {first} != component table {comp}')
if tot(yu) + tot(cu) + doubles != all_sel:
    fail.append(f'undoubled yellow {tot(yu)} + undoubled chain {tot(cu)} + doubles {doubles} != selections {all_sel}')
if tot(yu) > yellow_sel or tot(cu) > chain_sel: fail.append('an undoubled histogram exceeds its selection total')
base = H.get('base_values_all_selections') or {}
if tot(base) != all_sel: fail.append(f'base_values_all_selections has {tot(base)} samples, selections {all_sel}')
for k in set(base) | set(yu) | set(cu) | set(first):
    if base.get(k, 0) != yu.get(k, 0) + cu.get(k, 0) + first.get(k, 0): fail.append(f'base value {k}: sum mismatch')
notes = ' '.join(H.get('notes') or [])
if 'luckyNumbers lists the first component' in notes: fail.append('note claims luckyNumbers lists the first component')

n = summed = chained = 0
for line in open(rpath):
    o = json.loads(line).get('outcome')
    if not o: continue
    m = {a: b for a, b in o['lucky']}; targets = {x for c in o['chains'].values() for x in c}
    for k, v in o['doubles'].items():
        n += 1; summed += m.get(int(k)) == sum(v); chained += int(k) in targets
if n == 0 or summed != n: fail.append(f'captured doubles: {summed}/{n} carry the summed multiplier in luckyNumbers')
if chained == 0: fail.append('no captured doubled chain target: the split check is not exercised')

for f in fail: print('FAIL', f)
print(f'{len(fail)} failures; selections {all_sel} (yellow {yellow_sel}, chain {chain_sel}, doubled {doubles}); captured doubles {n}, on chain targets {chained}')
sys.exit(1 if fail else 0)
