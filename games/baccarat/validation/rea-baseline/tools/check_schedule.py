"""check_schedule.py [CADENCE.json DISTRIBUTIONS.json] -- checks the Normal schedule of the Baccarat spec ("Timing")
against every band row of its branches, composed intervals included, with the same derivation the bands use
(aggregate.derived). Exit 1 on any failure.

The acceptance rule (spec "Timing", BA-07):
- an interval (a `*_after_*` row, `result_after_last_face`, a hold or any row anchored on a beat other than the
  commit) lies inside its row's band_ms;
- an absolute beat (anchored on the commit) lies inside its row's band_ms, or -- the labelled 60 fps adaptation,
  because the capture machine's 30-80 ms frames stretched every absolute beat -- at or above the row's 60 fps
  estimate minus twice its residual sd and no later than the band's upper bound; a row with no 60 fps estimate
  (n < 8, or no spread of frame intervals: the low-confidence Banker-alone rows) is held by its interval rows
  instead, and must still be no later than its upper bound.
`balance_changed<-commit` is not checked: it mixes losing rounds, whose balance moves at the next bet; the credit
is checked as `credit<-winner_in`.
Branches: four cards (cards4, natural), Player draws alone and Banker draws alone (cards5), both draw (cards6);
the `all` rows apply to every branch."""
import json, os, sys
import aggregate as A

HERE = os.path.dirname(os.path.abspath(__file__))

# The Normal schedule, ms from committed.at (spec "Timing").
BACKS = {'P1': 1366, 'B1': 1426, 'P2': 1963, 'B2': 2355}
FACES = {'P1': 2538, 'P2': 3132, 'B1': 3642, 'B2': 4217}
RESULT_AFTER_LAST_FACE = 285
HOLD = 2000           # banner out after the result
CREDIT = 1965         # after the result
REBET = 1351          # after banner out
BETS_OPEN = 2457      # after banner out


def schedule(branch):
    s = {f'card_{k}_back': v for k, v in BACKS.items()} | {f'card_{k}_face': v for k, v in FACES.items()}
    b2 = FACES['B2']
    if branch == 'player':
        s['card_P3_back'] = b2 + 742; s['card_P3_face'] = s['card_P3_back'] + 374
    elif branch == 'banker':
        s['card_B3_back'] = b2 + 428; s['card_B3_face'] = s['card_B3_back'] + 346
    elif branch == 'both':
        s['card_P3_back'] = b2 + 742; s['card_B3_back'] = s['card_P3_back'] + 349
        s['card_P3_face'] = s['card_B3_back'] + 405; s['card_B3_face'] = s['card_P3_face'] + 586
    last = max(v for k, v in s.items() if k.endswith('_face'))
    s['winner_in'] = last + RESULT_AFTER_LAST_FACE
    s['balance_changed'] = s['winner_in'] + CREDIT
    s['winner_out'] = s['winner_in'] + HOLD
    s['button_label_back'] = s['winner_out'] + REBET
    s['bets_open'] = s['winner_out'] + BETS_OPEN
    return s


BRANCH_ROWS = {'four': ['all', 'cards4', 'natural'], 'player': ['all', 'cards5'], 'banker': ['all', 'cards5'], 'both': ['all', 'cards6']}


def check(bands_path, dist_path, out=print):
    bands = {(b['beat'], b['anchor'], b['branch']): b for b in json.load(open(bands_path))['bands'] if b['device'] == 'desktop' and b['mode'] == 'paid'}
    dist = {(r['beat'], r['anchor'], r['branch']): r for r in json.load(open(dist_path))['rows'] if r['device'] == 'desktop' and r['mode'] == 'paid'}
    fails = 0; checked = 0
    for branch, rows in BRANCH_ROWS.items():
        s = schedule(branch)
        out(f'{branch}: result {s["winner_in"]}, bets open {s["bets_open"]}')
        o = {'beats': s, 'bettor': 'win', 'mode': 'paid', 'player_cards': 3 if branch in ('player', 'both') else 2,
             'banker_cards': 3 if branch in ('banker', 'both') else 2}
        for (beat, anchor), v in sorted(A.derived(o).items()):
            if (beat, anchor) == ('balance_changed', 'commit'):
                continue
            for br in rows:
                b = bands.get((beat, anchor, br))
                if not b:
                    continue
                checked += 1; lo, hi = b['band_ms']
                if lo <= v <= hi:
                    continue
                fr = (dist.get((beat, anchor, br)) or {}).get('frame_regression')
                if anchor == 'commit' and fr and fr['at_16_7ms_frames'] - 2 * fr['resid_sd'] <= v <= hi:
                    out(f'  adapted  {beat}<-{anchor}/{br} {v} below band {b["band_ms"]}, above 60 fps floor {round(fr["at_16_7ms_frames"] - 2 * fr["resid_sd"], 1)}')
                    continue
                if anchor == 'commit' and not fr and v <= hi:
                    out(f'  adapted  {beat}<-{anchor}/{br} {v} below band {b["band_ms"]}, no 60 fps estimate: held by its interval rows')
                    continue
                fails += 1
                out(f'  FAIL     {beat}<-{anchor}/{br} {v} outside {b["band_ms"]}')
    out(f'{checked} row checks, {fails} failures')
    return fails


if __name__ == '__main__':
    args = sys.argv[1:] or [os.path.join(HERE, '..', 'cadence-bands.json'), os.path.join(HERE, '..', 'distributions.json')]
    sys.exit(1 if check(*args) else 0)
