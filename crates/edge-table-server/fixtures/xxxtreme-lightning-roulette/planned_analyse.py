#!/usr/bin/env python3
"""The strike planner's research fixtures (XLR-08), generated from the research, never by hand.

planned_analyse.py [--check]

Writes, beside this file:

- `planned-analyse.json`: the research's own sequencing (`tools/analyse.py` `planned`, run unmodified)
  for 0-9 forks x 0-3 restrikes, with every event start it computed traced out of the function, so the
  fork onsets come from the research and not from a re-implementation; plus the `planned` values
  `analyse.py` recorded for every observed round in `derived/rounds.jsonl`.
- `cadence-fixture.json`: a served-cadence-shaped strike timeline built from `cadence-bands.json`
  `configured.xxxtreme_lightning_timeline_ms` (the bundle's table) and the grill's fitted values
  (origin Q58, holds Q62/Q63, fork-board floor Q62, flap rule Q72). XLR-07 serves the same block;
  XLR-10 cross-checks against its Rust-generated `timeline.json`.

`--check` exits 1 when a file differs from what the generator writes.
"""
import ast
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..', '..', '..'))
BASE = os.path.join(ROOT, 'games', 'xxxtreme-lightning-roulette', 'validation', 'rea-baseline')
ANALYSE = os.path.join(BASE, 'tools', 'analyse.py')
BANDS = os.path.join(BASE, 'cadence-bands.json')
ROUNDS = os.path.join(BASE, 'derived', 'rounds.jsonl')


def load_planned():
    """`planned` from analyse.py, compiled alone (the module imports numpy and reads argv)."""
    tree = ast.parse(open(ANALYSE).read())
    fn = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == 'planned')
    scope = {}
    exec(compile(ast.Module(body=[fn], type_ignores=[]), ANALYSE, 'exec'), scope)
    return scope['planned']


def traced(planned, chain_n, double_n):
    """Run `planned` and record each `ev(dur, delay)` call's start, in call order."""
    calls = []

    def tracer(frame, event, arg):
        if frame.f_code.co_name != 'ev':
            return tracer
        if event == 'return':
            calls.append({'duration': frame.f_locals['dur'], 'delay': frame.f_locals['delay'],
                          'start': arg})
        return tracer

    sys.settrace(tracer)
    try:
        result = planned({'chain_n': chain_n, 'double_n': double_n})
    finally:
        sys.settrace(None)
    return result, calls


def planned_fixture():
    planned = load_planned()
    cases = []
    for forks in range(10):
        for restrikes in range(4):
            result, calls = traced(planned, forks, restrikes)
            # analyse.py's call order: camera, gather, strike, highlight, multiplier (5); on fork
            # rounds the before-chain pause and pre-chain cue (2), then three calls per fork whose
            # first is the fork's strike.
            fork_onsets = [calls[7 + 3 * i]['start'] for i in range(forks)]
            cases.append({
                'forks': forks,
                'restrikes': restrikes,
                'events': calls,
                'fork_onsets_ms': fork_onsets,
                'board_ms': result['tombstones'],
                'timeline_total_ms': result['timeline_total'],
            })
    rounds = []
    for line in open(ROUNDS):
        r = json.loads(line)
        if not r.get('outcome') or not r.get('planned'):
            continue
        o = r['outcome']
        rounds.append({
            'session': r['session'],
            'round': r['round'],
            'forks': o['chain_n'],
            'restrikes': o['double_n'],
            'board_ms': r['planned']['tombstones'],
            'timeline_total_ms': r['planned']['timeline_total'],
        })
    return {
        'source': 'games/xxxtreme-lightning-roulette/validation/rea-baseline/tools/analyse.py planned '
                  '(run unmodified, ev() starts traced) and derived/rounds.jsonl planned',
        'generator': 'crates/edge-table-server/fixtures/xxxtreme-lightning-roulette/planned_analyse.py',
        'units': 'ms from the timeline origin',
        'cases': cases,
        'rounds': rounds,
    }


def ev(event, duration, delay):
    return {'event': event, 'duration_ms': duration, 'delay_ms': delay}


def cadence_fixture():
    t = json.load(open(BANDS))['configured']['xxxtreme_lightning_timeline_ms']
    fork = lambda first: [  # noqa: E731
        ev('fork', t['redChainStrikeDuration'], 0 if first else t['redChainStrikeDelay']),
        ev('fork_tag', 0, t['redChainShowMultiplierDelay']),
        ev('fork_cell', t['redChainHighlightBetSpotDuration'], t['redChainHighlightBetSpotDelay']),
    ]
    timeline = {
        'rule': "each event starts at the previous event's end plus its delay (tools/analyse.py planned)",
        'origin_ms': 1780,
        'strike': [
            ev('camera_focus', 0, 0),
            ev('charge', t['yellowGatheringDuration'], 0),
            ev('strike', t['yellowStrikeDuration'], t['yellowStrikeDelay']),
            ev('cells', 0, t['yellowBetSpotHighlightDelay']),
            ev('tags', 1, t['yellowMultiplierShowDelay']),
        ],
        'forks': {
            'before': [
                ev('fork_pause', t['beforeChainAnimationDelay'], 0),
                ev('fork_warning', 0, t['beforePreChainSoundDelay']),
            ],
            'first': fork(True),
            'next': fork(False),
        },
        'restrike': [
            ev('restrike_dim', 0, t['doubleGatheringDelay']),
            ev('restrike_charge', t['doubleGatheringDuration'], 0),
            ev('restrike_strike', t['doubleStrikeDuration'], t['doubleStrikeDelay']),
            ev('restrike_cells', 0, t['doublesBetSpotHighlightDelay']),
            ev('restrike_tags', 1, t['doublesShowMultiplierDelay']),
        ],
        'board': {
            'duration_ms': 1,
            'delay_ms': t['tombstoneDelayWhenNoDoubles'],
            'delay_after_restrike_ms': t['tombstoneDelayWithDoubles'],
        },
        'holds': {'after_forks_ms': 1620, 'after_restrike_ms': 1200},
        'fork_board_floor_ms': 8600,
        'flap': {'ms': 1100, 'modules': 3, 'per_module_ms': 90, 'max_ms': 1750},
    }
    return {
        'source': {
            'campaign': 'games-local REA deconstruction 2026-10-21',
            'table': 'games/xxxtreme-lightning-roulette/validation/rea-baseline/cadence-bands.json '
                     'configured.xxxtreme_lightning_timeline_ms',
            'fitted': 'grill-log Q58 (origin), Q62/Q63 (holds, floor), Q72 (flap)',
            'note': 'a test fixture shaped as the served table (spec "Cadence and the Result stamp"); '
                    'one timeline at every rate',
        },
        'rates': {
            'normal': {'local': {'timeline': timeline}},
            'turbo': {'local': {'timeline': timeline}},
        },
    }


def main():
    check = '--check' in sys.argv
    stale = []
    for name, value in (('planned-analyse.json', planned_fixture()),
                        ('cadence-fixture.json', cadence_fixture())):
        path = os.path.join(HERE, name)
        text = json.dumps(value, indent=1) + '\n'
        if check:
            if not os.path.exists(path) or open(path).read() != text:
                stale.append(name)
        else:
            open(path, 'w').write(text)
    if stale:
        print('stale: ' + ', '.join(stale), file=sys.stderr)
        sys.exit(1)


if __name__ == '__main__':
    main()
