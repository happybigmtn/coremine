"""CM-36 chip collection on desktop 1440x900 (camera holds the 3/4 overview through the result):
the losing straight-up chip on 17 fades where it sits; on a Red win payout chips arrive beside the Red chip.
Brightness of small boxes around each chip, per frame, from the result to the camera's move back.
Usage: chips.py SESSION_DIR ANALYSIS_JSONL > analysis/chips-<session>.jsonl"""
import json
import sys

import numpy as np

from media import frames

BOX17 = (906, 428, 930, 448)     # chip on 17 in the overview pose (x0, y0, x1, y1), 1440x900 frame
BOXRED = (926, 540, 970, 572)    # chip on Red plus room for payout chips
RED = {'1', '3', '5', '7', '9', '12', '14', '16', '18', '19', '21', '23', '25', '27', '30', '32', '34', '36'}


def main(d, rows_path):
    d = d.rstrip('/')
    name = d.split('/')[-1]
    rows = [json.loads(l) for l in open(rows_path) if json.loads(l)['session'] == name]
    fr = json.load(open(f'{d}/frames.json'))
    ts = np.array([x['ts'] for x in fr])
    wins = []
    for r in rows:
        b = r['beats']
        if b.get('result_banner') is None or b.get('cam_to_grid_start') is None:
            continue
        wins.append((r, r['t0'] + b['result_banner'] - 1000, r['t0'] + b['cam_to_grid_start'] - 30))
    series = {id(w[0]): [] for w in wins}
    lo = min(w[1] for w in wins); hi = max(w[2] for w in wins)
    for i, im in enumerate(frames(f'{d}/screencast.mkv', gray=True)):
        if i >= len(ts) or ts[i] > hi:
            break
        if ts[i] < lo:
            continue
        for r, a, z in wins:
            if a <= ts[i] <= z:
                x0, y0, x1, y1 = BOX17; X0, Y0, X1, Y1 = BOXRED
                series[id(r)].append((ts[i], float(im[y0:y1, x0:x1].mean()), float(im[Y0:Y1, X0:X1].mean())))
    for r, a, z in wins:
        s = np.array(series[id(r)])
        if len(s) < 30:
            continue
        t0 = r['t0']; res = r['beats']['result_banner']
        t = s[:, 0] - t0
        out = {'session': name, 'round': r['round'], 'outcome': r['outcome'], 'result': r['result']}
        # losing chip on 17 (every round except a 17): fade = brightness falls from its pre-result level
        if r['result'] != '17':
            pre = s[t < res, 1].mean(); post = s[-10:, 1].mean()
            if pre - post > 15:
                lvl10 = pre - 0.1 * (pre - post); lvl90 = pre - 0.9 * (pre - post)
                i10 = int(np.argmax(s[:, 1] < lvl10)); i90 = int(np.argmax(s[:, 1] < lvl90))
                out['losing_chip_fade_start'] = round(float(t[i10]), 1)
                out['losing_chip_fade_end'] = round(float(t[i90]), 1)
                out['losing_chip_fade_start_after_result'] = round(float(t[i10] - res), 1)
            out['chip17_contrast'] = round(float(pre - post), 1)
        # Red chip: on a loss it fades like the 17 chip; on a win it stays, then is collected later
        pre = s[t < res, 2].mean(); fin = s[-10:, 2].mean(); span = pre - fin
        if abs(span) > 15:
            red_won = r['result'] in RED
            if not red_won:
                k = np.where((t > res) & (np.abs(s[:, 2] - pre) > 0.1 * abs(span)))[0]
                if len(k):
                    out['red_chip_fade_start_after_result'] = round(float(t[k[0]] - res), 1)
            else:
                k = np.where((t > res + 1000) & (np.abs(s[:, 2] - fin) < 0.2 * abs(span)))[0]
                if len(k):
                    out['winning_chip_removed_after_result'] = round(float(t[k[0]] - res), 1)
        print(json.dumps(out))


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2])
