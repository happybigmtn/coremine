"""Check the frozen Lightning Blackjack cadence bands (standard library only).
Usage: python3 check_cadence.py [cadence-bands.json]   (exit 0 when every check holds)
- the table's offered Playback Rates are recorded, and every offered rate has a profile;
- desktop has at least 40 analysed rounds and phone portrait at least 10, with win and lose outcomes;
- the opening deal, the decision prompt, the dealer phase, the result, the collection and betting-open
  beats exist on desktop, and the camera moves carry their configured value beside the observation;
- every row has an anchor, a branch, a kind, a tolerance and a band, and min <= p10 <= median <= p90 <= max;
- at least four audio cue rows exist on desktop.
"""
import json
import os
import sys

path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '..', 'cadence-bands.json')
C = json.load(open(path))
fail = []
rates = C['playback_rates']['offered']
for r in rates:
    if r not in C['profiles']:
        fail.append(f'no profile for offered rate {r}')
P = C['profiles'].get('normal', {})
for dev, n in (('desktop', 40), ('portrait', 10)):
    d = P.get(dev)
    if not d:
        fail.append(f'{dev}: missing'); continue
    if d['rounds'] < n:
        fail.append(f'{dev}: only {d["rounds"]} rounds (< {n})')
    for o in ('win', 'lose'):
        if not d['outcomes'].get(o):
            fail.append(f'{dev}: no {o} rounds')
    for b in d['beats']:
        o = b['observed']
        if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']):
            fail.append(f'{dev}/{b["beat"]}/{b["branch"]}: unordered {o}')
        for k in ('anchor', 'branch', 'kind', 'tolerance_ms', 'band_ms'):
            if b.get(k) is None:
                fail.append(f'{dev}/{b["beat"]}: no {k}')
        if b['beat'].startswith('camera_') and not b.get('configured'):
            fail.append(f'{dev}/{b["beat"]}: camera move without configured value')
D = {b['beat'] for b in P.get('desktop', {}).get('beats', [])}
for need in ('game_to_p1', 'p1_to_d1', 'd1_to_p2', 'p2_to_first_prompt', 'resolved_to_hole', 'hole_to_draw1',
             'last_dealer_card_to_result', 'result_to_markers_cleared', 'markers_cleared_to_betting_open',
             'resolved_to_betting_open', 'hit_reply_to_land', 'camera_to_seat_view', 'camera_to_dealer_view',
             'camera_to_payout_view', 'camera_to_betting_view'):
    if need not in D:
        fail.append(f'desktop: no beat {need}')
if sum(1 for b in P.get('desktop', {}).get('beats', []) if b['kind'] == 'audio') < 4:
    fail.append('desktop: fewer than four audio cue rows')
for f in fail:
    print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)
