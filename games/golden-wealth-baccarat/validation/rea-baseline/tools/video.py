"""video.py RAW ROUNDS_JSONL > rounds-video.jsonl -- pixel beats per round from SESSION/signals.json (signals.py),
anchored on each round's commit (analyse.py). Beats in ms from commit; *_dur in ms.
  golden_in_k   first frame with slot k (1..5, left to right) more than 15% gold (betting pose; desktop and 1024x768)
  golden_first / golden_all: first frame the Golden band rises 0.01 above its pre-round level / reaches 90% of its plateau
  cam_runs      every camera move: contiguous frames whose scenery motion exceeds 3% of the move's peak (gaps < 150 ms)
  faces         each rise in near-white felt pixels (a card face turned up), clustered within 250 ms: every
                detection, kept as evidence
  face_reconcile {resolved, reason}: faces.py's check against the server's card count and the reveal order; only
                a resolved round's faces are frozen into a band (GW-R1)
  golden_out    the Golden band falls under 20% of its plateau after the result
  felt_clear    near-white felt pixels back under 1.5x their pre-round level after the result (cards collected)"""
import json, sys, os, bisect
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # the shared faces.py, also under python -I
from faces import reconcile
raw, rj = sys.argv[1:3]
rounds = [json.loads(l) for l in open(rj)]
cache = {}
def sig(sess):
    if sess not in cache:
        p = os.path.join(raw, sess, 'signals.json')
        cache[sess] = json.load(open(p)) if os.path.exists(p) else None
    return cache[sess]
for r in rounds:
    s = sig(r['session']); out = {'session': r['session'], 'round': r['round']}
    if not s: print(json.dumps(out)); continue
    rows = [x for x in s['rows'] if x[0]]
    c = r['commit_epoch']; b = r['beats']
    res = b.get('result'); bo = b.get('bets_open') or (res + 6000 if res else 20000)
    W = [(x[0] - c, *x[1:]) for x in rows if -1500 <= x[0] - c <= bo + 2500]
    if len(W) < 20: print(json.dumps(out)); continue
    dts = [W[i + 1][0] - W[i][0] for i in range(len(W) - 1)]; dts.sort()
    out['frame_dt_median'] = round(dts[len(dts) // 2], 1); out['frame_dt_p90'] = round(dts[int(len(dts) * .9)], 1)
    # camera runs
    runs = []; cur = None
    for t, m, *_ in W:
        if m > 1.0:
            if cur and t - cur['last'] < 150: cur['last'] = t; cur['peak'] = max(cur['peak'], m)
            else:
                cur = {'first': t, 'last': t, 'peak': m}; runs.append(cur)
    cams = []
    for run in runs:
        thr = 0.03 * run['peak']
        i0 = next(i for i, x in enumerate(W) if x[0] == run['first']); i1 = next(i for i, x in enumerate(W) if x[0] == run['last'])
        while i0 > 0 and W[i0 - 1][1] > thr and W[i0][0] - W[i0 - 1][0] < 150: i0 -= 1
        while i1 < len(W) - 1 and W[i1 + 1][1] > thr and W[i1 + 1][0] - W[i1][0] < 150: i1 += 1
        # a move's first visible change is one frame after its true start: report the previous frame time as start
        st = W[i0 - 1][0] if i0 > 0 else W[i0][0]
        if W[i1][0] - st >= 250: cams.append({'start': round(st), 'end': round(W[i1][0]), 'dur': round(W[i1][0] - st), 'peak': round(run['peak'], 1)})
    out['cam_runs'] = cams
    # an eased move at a 40-60 ms frame interval can dip under the motion threshold mid-way: merge runs < 600 ms apart
    merged = []
    for m in cams:
        if merged and m['start'] - merged[-1]['end'] < 600:
            merged[-1]['end'] = m['end']; merged[-1]['dur'] = merged[-1]['end'] - merged[-1]['start']; merged[-1]['peak'] = max(merged[-1]['peak'], m['peak'])
        else: merged.append(dict(m))
    out['cam_moves'] = merged
    deal = next((m for m in merged if 2000 < m['start'] < (res or 15000)), None)
    ret = next((m for m in merged if res and m['start'] > res), None)
    if deal: out['cam_to_deal_start'], out['cam_to_deal_end'], out['cam_to_deal_dur'] = deal['start'], deal['end'], deal['dur']
    if ret: out['cam_to_table_start'], out['cam_to_table_end'], out['cam_to_table_dur'] = ret['start'], ret['end'], ret['dur']
    # golden slots and band
    pre = [x for x in W if x[0] < 0]
    g0 = sum(x[2] for x in pre) / max(1, len(pre)); w0 = sum(x[3] for x in pre) / max(1, len(pre))
    lim = deal['start'] if deal else (res or 9000)
    slots = s.get('slots') or []
    for k in range(len(slots)):
        t = next((x[0] for x in W if 0 < x[0] < lim and len(x) > 4 and x[4] and x[4][k] > 0.15), None)
        out[f'golden_in_{k + 1}'] = round(t) if t is not None else None
    gm = max((x[2] for x in W if 0 < x[0] < lim), default=0)
    if gm > g0 + 0.02:
        out['golden_first'] = round(next(x[0] for x in W if 0 < x[0] and x[2] > g0 + 0.01))
        plateau = max(x[2] for x in W if 0 < x[0] < lim)
        out['golden_all'] = round(next(x[0] for x in W if 0 < x[0] and x[2] >= 0.9 * plateau))
        if res: out['golden_out'] = next((round(x[0]) for x in W if x[0] > res and x[2] < g0 + 0.2 * (plateau - g0)), None)
    # card faces: rises of the near-white fraction after the deal camera arrives
    t_from = deal['end'] - 300 if deal else (out.get('golden_all') or 4000)
    faces = []; idx = [x[0] for x in W]
    for i, x in enumerate(W):
        if x[0] < t_from or (res and x[0] > res + 1500): continue
        j = bisect.bisect_left(idx, x[0] - 160); j = max(0, min(j, i - 1))
        if x[3] - W[j][3] > 0.0022:
            if faces and x[0] - faces[-1]['last'] < 250: faces[-1]['last'] = x[0]
            else: faces.append({'first': x[0], 'last': x[0]})
    out['faces'] = [round(f['first']) for f in faces]
    rc = reconcile(out['faces'], r.get('cards_dealt'), res)
    out['face_reconcile'] = {'resolved': True} if rc['resolved'] else {'resolved': False, 'reason': rc['reason']}
    if res:
        out['felt_clear'] = next((round(x[0]) for x in W if x[0] > res + 500 and x[3] < max(1.5 * w0, w0 + 0.001)), None)
    print(json.dumps(out))
