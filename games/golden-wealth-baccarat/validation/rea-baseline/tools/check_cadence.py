"""check_cadence.py [CADENCE_JSON [ROUNDS_JSONL]] -- check of the frozen bands against the rounds they came from:
  structure  every row has n >= 1, min <= p10 <= median <= p90 <= max, a known anchor/kind, a tolerance equal to its
             kind's, and every device's outcome and card counts add up to its rounds
  order      no duration row has a negative minimum unless it is a declared signed lead ('signed': reason); the
             reveal-order rows (REVEAL_ORDER) may never be signed or negative
  faces      every round's face detections are re-reconciled with its card count and result (faces.py): a device's
             face_detections must list exactly the rounds that fail, and each face row's n must equal the
             reconciled rounds it can hold, so extra or missing detections, or a last face after the result, can
             never be frozen
Prints 'cadence check: ok' or the failures and exits 1."""
import json, os, sys
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)  # faces.py, also under python -I
import faces as F  # noqa: E402

ANCHORS = {'commit', 'deal_input', 'result', 'credit', 'bets_open', 'duration', 'cam_to_table_start'}
# durations that are a later beat less an earlier one in the reference's reveal order, or a length
REVEAL_ORDER = {'face_last_to_result', 'golden_interval', 'cam_to_deal_dur', 'cam_to_table_dur', 'card_slide_interval',
                'golden_all_to_cam', 'bets_open_after_credit', 'hud_in_dur', 'result_banner_dur', 'golden_reveal_sound_dur',
                'result_sound_dur'}
# face rows: (beat) -> index into the reconciled faces (-1 = the last)
FACE_ROWS = {'face_1': 0, 'face_2': 1, 'face_3': 2, 'face_4': 3, 'face_last_to_result': -1}
BRANCH = {'all': lambda x: True, 'cards_4': lambda x: x['cards_dealt'] == 4, 'cards_5': lambda x: x['cards_dealt'] == 5,
          'cards_6': lambda x: x['cards_dealt'] == 6}


def in_branch(x, branch):
    return BRANCH[branch](x) if branch in BRANCH else x['outcome'] == branch


def structure(c):
    bad = []; kinds = c['tolerance_ms']
    if c['playback_rates']['offered'] != ['normal']: bad.append('playback rates changed: re-measure every profile')
    for dev, b in c['devices'].items():
        if sum(b['outcomes'].values()) != b['rounds']: bad.append(f'{dev}: outcomes do not sum to rounds')
        if sum(b['cards_dealt'].values()) != b['rounds']: bad.append(f'{dev}: cards_dealt does not sum to rounds')
        seen = set()
        for r in b['beats']:
            k = (r['beat'], r['branch']); o = r['observed']
            if k in seen: bad.append(f'{dev}: duplicate row {k}')
            seen.add(k)
            if r['kind'] not in kinds or r['tolerance_ms'] != kinds[r['kind']]: bad.append(f'{dev} {k}: kind/tolerance')
            if r['anchor'] not in ANCHORS: bad.append(f'{dev} {k}: anchor {r["anchor"]}')
            if o['n'] < 1 or not (o['min'] <= o['p10'] <= o['median'] <= o['p90'] <= o['max']): bad.append(f'{dev} {k}: order {o}')
            if r['anchor'] == 'duration' and o['min'] < 0 and (not r.get('signed') or r['beat'] in REVEAL_ORDER):
                bad.append(f'{dev} {k}: negative duration {o["min"]} (the beat order forbids it)')
            if r.get('signed') and r['beat'] in REVEAL_ORDER: bad.append(f'{dev} {k}: a reveal-order row cannot be signed')
    return bad


def face_evidence(c, rounds):
    bad = []
    for dev, b in c['devices'].items():
        rs = [x for x in rounds if x.get('device_key') == dev]
        verdict = {(x['session'], x['round']): F.of_round(x) for x in rs}
        failing = {k: v['reason'] for k, v in verdict.items() if not v['resolved']}
        fd = b.get('face_detections')
        if fd is None:
            bad.append(f'{dev}: no face_detections record'); continue
        listed = {(u['session'], u['round']): u['reason'] for u in fd['unresolved']}
        for k, why in sorted(failing.items()):
            if listed.get(k) != why: bad.append(f'{dev}: {k[0]} round {k[1]} does not reconcile ({why}) but is not listed so')
        for k in sorted(set(listed) - set(failing)): bad.append(f'{dev}: {k[0]} round {k[1]} listed unresolved but reconciles')
        if fd['resolved'] != len(rs) - len(failing): bad.append(f'{dev}: face_detections.resolved {fd["resolved"]} != {len(rs) - len(failing)}')
        for r in b['beats']:
            idx = FACE_ROWS.get(r['beat'])
            if idx is None: continue
            ok = [x for x in rs if in_branch(x, r['branch']) and verdict[(x['session'], x['round'])]['resolved']
                  and x['dom'].get('result') is not None]
            if r['observed']['n'] != len(ok):
                bad.append(f'{dev} {r["beat"]}/{r["branch"]}: n {r["observed"]["n"]} but {len(ok)} reconciled rounds')
    return bad


def check(c, rounds):
    """Every failure of the bands `c` frozen from the round records `rounds`; [] when they pass."""
    return structure(c) + face_evidence(c, rounds)


def main(argv):
    base = os.path.join(HERE, '..')
    p = argv[0] if argv else os.path.join(base, 'cadence-bands.json')
    rj = argv[1] if len(argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(p)), 'rounds.jsonl')
    bad = check(json.load(open(p)), [json.loads(l) for l in open(rj) if l.strip()])
    print('cadence check: ok' if not bad else '\n'.join(bad)); return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
