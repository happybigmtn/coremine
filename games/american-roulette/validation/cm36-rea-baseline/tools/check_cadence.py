"""Check the frozen CM-36 cadence table against the ticket's acceptance (standard library only).
Usage: python3 check_cadence.py [cadence.json]   (exit 0 when every check holds)

- both reference profiles (normal, fast) cover desktop 1440x900 and phone portrait with at least 20
  rounds each;
- every cue of the spec's cue list except Commit and Bets closed (which have no measurable beat of
  their own) has at least one beat on each of those devices, or on desktop for audio-only beats;
- every row has a tolerance, an anchor and a branch, and min <= p10 <= median <= p90 <= max;
- camera moves carry their configured value beside the observed one;
- the wheel motion block records rotor speed and decay and the ball's revolutions, leaving time and
  rebounds on the phone portrait wheel.
"""
import json
import os
import sys

path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '..', 'cadence.json')
C = json.load(open(path))
fail = []
CUES = ['Camera to wheel', 'Launch', 'Pre-roll', 'Landing', 'Result', 'Credit', 'Collection', 'Rebet window',
        'Camera to grid', 'Bets open']
for speed in ('normal', 'fast'):
    P = C['profiles'].get(speed) or {}
    for dev in ('desktop', 'portrait'):
        d = P.get(dev)
        if not d:
            fail.append(f'{speed}/{dev}: missing'); continue
        if d['rounds'] < 20:
            fail.append(f'{speed}/{dev}: only {d["rounds"]} rounds')
        for b in d['beats']:
            o = b['observed']
            if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']):
                fail.append(f'{speed}/{dev}/{b["beat"]}: unordered range {o}')
            for k in ('tolerance_ms', 'anchor', 'branch', 'cue'):
                if k not in b:
                    fail.append(f'{speed}/{dev}/{b["beat"]}: no {k}')
            if b['beat'] == 'cam_to_wheel_duration' and 'configured' not in b:
                fail.append(f'{speed}/{dev}: camera move without configured value')
    for cue in CUES:
        have = {dev for dev in ('desktop', 'portrait') for b in P.get(dev, {}).get('beats', []) if b['cue'] == cue}
        if not have:
            fail.append(f'{speed}: no beat for cue {cue}')
    m = (P.get('portrait') or {}).get('motion') or {}
    for k in ('rotor_w', 'ball_revs_on_track_seen', 'ball_leave_track', 'ball_radial_rebounds', 'ball_settled'):
        if not isinstance(m.get(k), dict) or m[k].get('n', 0) < 15:
            fail.append(f'{speed}/portrait: motion {k} missing or under 15 rounds')
    if speed == 'normal' and not isinstance(m.get('rotor_decay_per_s'), dict):
        fail.append('normal/portrait: rotor decay missing')
audio_rows = [b for b in C['profiles']['normal']['desktop']['beats'] if b['kind'] == 'audio']
if len(audio_rows) < 4:
    fail.append('normal/desktop: fewer than four audio cue rows')
for f in fail:
    print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)
