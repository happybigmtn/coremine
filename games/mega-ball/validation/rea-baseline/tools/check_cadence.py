#!/usr/bin/env python3
"""Check the frozen Mega Ball cadence bands (standard library only).
Usage: python3 check_cadence.py [cadence-bands.json]   (exit 0 when every check holds)

- all three Playback Rates the reference offers (fast, normal, slow = "Relax") are present;
- every row has a cue, beat, anchor, kind, tolerance and a source (configured, derived, reported via a
  row's `reported`, unmeasured, not_applicable); unmeasured and not_applicable rows carry a note;
- configured rows equal the bundle-facts.json value at `fact` (times `fact_scale`); a text fact must state
  the value in seconds; derived rows equal the sum of their `formula` terms, lo <= hi;
- the ball-cadence rows hold the bundle's per-ball delay table exactly, and ball_1_to_ball_20 equals
  their sum over balls 2..20;
- every reported figure's quote is found verbatim in the research document (its line is printed), and the
  figure lies within its derived or configured band, widened by tolerance, rounding and one 60 fps frame,
  or the row records the difference as an open `gap` (printed, not failed);
- measured rows (`observed` set by tools/aggregate.py after a capture) have min <= p10 <= median <= p90 <= max,
  and every measured configured or derived beat's median lies within its band widened by tolerance plus one
  frame (ball 2..16 pooled: twice the tolerance), or the row records the difference as an open `gap`
  (printed, not failed);
- the Normal profile names the round's core cues, and each rate lists the sound cues with their trigger.
"""
import json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, '..', 'cadence-bands.json')
C = json.load(open(path))
F = json.load(open(os.path.join(HERE, '..', 'bundle-facts.json')))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..', '..', '..', '..'))
FRAME = 16.7
fail = []


def fact(p):
    cur = F
    for part in p.replace(']', '').replace('[', '.').split('.'):
        cur = cur[int(part)] if isinstance(cur, list) else cur[part]
    return cur


def terms(ts):
    return sum(t if isinstance(t, (int, float)) else fact(t) for t in ts)


def band(b):
    if b['source'] == 'configured' and b.get('configured_ms') is not None:
        return b['configured_ms'], b['configured_ms']
    if b['source'] == 'derived':
        return b['derived_ms']['lo'], b['derived_ms']['hi']
    return None


docs = {}
for speed in ('fast', 'normal', 'slow'):
    P = C['profiles'].get(speed)
    if not P:
        fail.append(f'{speed}: missing'); continue
    rows = {b['beat']: b for b in P['beats']}
    for b in P['beats']:
        tag = f'{speed}/{b.get("beat")}'
        for k in ('cue', 'beat', 'anchor', 'kind', 'tolerance_ms', 'source'):
            if k not in b:
                fail.append(f'{tag}: no {k}')
        src = b.get('source')
        if src in ('unmeasured', 'not_applicable') and 'note' not in b:
            fail.append(f'{tag}: {src} row without a note')
        if src == 'configured':
            v = fact(b['fact'])
            if isinstance(v, (int, float)):
                if b.get('configured_ms') != round(v * b.get('fact_scale', 1)):
                    fail.append(f'{tag}: configured {b.get("configured_ms")} but {b["fact"]} = {v}')
            elif b.get('configured_ms') is None or f'{b["configured_ms"] / 1000:g} s' not in v:
                fail.append(f'{tag}: text fact {b["fact"]} does not state {b.get("configured_ms")} ms')
        elif src == 'derived':
            lo, hi = terms(b['formula']['lo']), terms(b['formula']['hi'])
            if (lo, hi) != (b['derived_ms']['lo'], b['derived_ms']['hi']) or lo > hi:
                fail.append(f'{tag}: derived {b["derived_ms"]} but formula gives {lo}..{hi}')
        elif src not in ('unmeasured', 'not_applicable'):
            fail.append(f'{tag}: unknown source {src}')
        rep = b.get('reported')
        if rep:
            doc = docs.setdefault(rep['source_doc'], open(os.path.join(ROOT, rep['source_doc'])).read().split('\n'))
            line = next((i + 1 for i, l in enumerate(doc) if rep['quote'] in l), None)
            if line is None:
                fail.append(f'{tag}: quote not found in {rep["source_doc"]}: {rep["quote"]}')
            else:
                print(f'reported {tag}: {rep["source_doc"]}:{line} "{rep["quote"]}"')
            bd = band(b)
            if bd:
                val = rep['value_ms'] if isinstance(rep['value_ms'], list) else [rep['value_ms']] * 2
                slack = b['tolerance_ms'] + rep['precision_ms'] + FRAME
                if val[1] < bd[0] - slack or val[0] > bd[1] + slack:
                    if b.get('gap') and abs(min(abs(val[0] - bd[1]), abs(val[1] - bd[0])) - b['gap']['ms']) <= slack:
                        print(f'GAP {tag}: reported {rep["value_ms"]} vs band {bd}: recorded gap of {b["gap"]["ms"]} ms (open)')
                    else:
                        fail.append(f'{tag}: reported {rep["value_ms"]} outside band {bd} +- {slack}')
        o = b.get('observed')
        if o is not None:
            if not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']):
                fail.append(f'{tag}: unordered range {o}')
            # every measured configured or derived beat against its band (MB-26): the median within the
            # band widened by the row's tolerance and one frame (ball 2..16 pooled: twice the tolerance);
            # outside it fails unless the row records the difference as an open `gap`
            bd = band(b)
            if bd:
                slack = b['tolerance_ms'] * (2 if b['beat'] == 'interval_balls_2_to_16' else 1) + FRAME
                med = o['median']
                if med < bd[0] - slack or med > bd[1] + slack:
                    off = med - bd[1] if med > bd[1] else bd[0] - med
                    if b.get('gap') and abs(off - b['gap']['ms']) <= slack:
                        print(f'GAP {tag}: measured median {med} vs band {bd}: recorded gap of {b["gap"]["ms"]} ms (open)')
                    else:
                        fail.append(f'{tag}: measured median {med} outside band {bd} +- {slack}')
    # the per-ball delay table, exactly
    table = F['ball_draw_delays'][f'{speed}_ms']
    want = {'interval_balls_2_to_16': set(table[:15]), **{f'interval_ball_{k}': {table[k - 2]} for k in (17, 18, 19, 20)}}
    for beat, vals in want.items():
        if len(vals) != 1 or beat not in rows or rows[beat].get('configured_ms') not in vals:
            fail.append(f'{speed}/{beat}: does not hold the delay table {sorted(vals)}')
    total = sum(table[:19])
    if 'ball_1_to_ball_20' not in rows or rows['ball_1_to_ball_20']['derived_ms']['lo'] != total:
        fail.append(f'{speed}/ball_1_to_ball_20: expected {total}')
    cues = {b['cue'] for b in P['beats']}
    if speed == 'normal':
        for cue in ('First ball', 'Ball cadence', 'Last ball', 'Mega multiplier lands', 'Mega Ball drawn', 'Result', 'Bets open', 'Round'):
            if cue not in cues:
                fail.append(f'normal: no beat for cue {cue}')
    ac = C.get('audio_cues', {}).get(speed, [])
    names = ' '.join(a['cue'] for a in ac)
    for cue in ('FpPlaySound', 'BallTick', 'WheelLaunchSound', 'MultiplierLand', 'FinalBallShownSound', 'NoWin', 'BetsOpenedBgmSound'):
        if cue not in names:
            fail.append(f'{speed}: sound cue {cue} missing')
    for a in ac:
        if 'fires' not in a or 'anchor' not in a or 'source' not in a:
            fail.append(f'{speed}: sound cue {a.get("cue")} lacks fires/anchor/source')
for f in fail:
    print('FAIL', f)
print('cadence check:', 'ok' if not fail else f'{len(fail)} failures')
sys.exit(1 if fail else 0)
