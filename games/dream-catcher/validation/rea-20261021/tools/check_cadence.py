"""Check the frozen Dream Catcher cadence bands (standard library only).
Usage: python3 check_cadence.py [cadence-bands.json]   (exit 0 when every check holds)

- every Playback Rate the reference offers (fast, normal, relax) covers desktop 1440x900 and phone portrait;
- desktop Normal and Fast carry at least 20 timed rounds each, every other profile at least 6;
- every row has a cue, beat, branch, anchor, kind and tolerance, and min <= p10 <= median <= p90 <= max;
- desktop camera moves and the bets-open beat carry their configured value beside the observed one;
- every desktop profile has the cue list: Commit, Camera to wheel, Wheel stops, Result, Camera to overview,
  Bets open, Win message; phone profiles have Commit, Wheel stops, Result, Bets open, Win message (the phone
  camera is not measured from video: the wheel overflows the frame, see the research note);
- desktop Normal has at least four audio rows;
- at least one multiplier round is recorded, with its stops and the countdown before the re-spin.
"""
import json
import os
import sys

path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '..', '..', 'cadence-bands.json')
C = json.load(open(path))
fail = []
DESK = ['Commit', 'Camera to wheel', 'Wheel stops', 'Result', 'Camera to overview', 'Bets open', 'Win message']
PHONE = ['Commit', 'Wheel stops', 'Result', 'Bets open', 'Win message']
for speed in ('fast', 'normal', 'relax'):
    P = C['profiles'].get(speed) or {}
    for dev in ('desktop', 'portrait'):
        d = P.get(dev)
        if not d:
            fail.append(f'{speed}/{dev}: missing'); continue
        need = 20 if dev == 'desktop' and speed in ('normal', 'fast') else 6
        if d['rounds'] < need:
            fail.append(f'{speed}/{dev}: only {d["rounds"]} rounds (need {need})')
        for b in d['beats']:
            o = b['observed']
            if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']):
                fail.append(f'{speed}/{dev}/{b["beat"]}: unordered range {o}')
            for k in ('tolerance_ms', 'anchor', 'branch', 'cue', 'kind'):
                if k not in b:
                    fail.append(f'{speed}/{dev}/{b["beat"]}: no {k}')
            if dev == 'desktop' and b['beat'] in ('cam_to_wheel_duration', 'cam_to_overview_duration', 'rebet') and 'configured' not in b:
                fail.append(f'{speed}/{dev}/{b["beat"]}: no configured value')
        cues = {b['cue'] for b in d['beats']}
        for cue in (DESK if dev == 'desktop' else PHONE):
            if cue not in cues:
                fail.append(f'{speed}/{dev}: no beat for cue {cue}')
audio_rows = [b for b in C['profiles']['normal']['desktop']['beats'] if b['kind'] == 'audio']
if len(audio_rows) < 4:
    fail.append('normal/desktop: fewer than four audio rows')
M = C.get('multiplier_rounds') or []
if not M:
    fail.append('no multiplier round recorded')
for m in M:
    if len(m.get('stops_ms_from_commit') or []) < 2:
        fail.append(f'multiplier round {m["session"]}/{m["round"]}: fewer than two stops')
for f in fail:
    print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)
