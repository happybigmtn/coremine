#!/usr/bin/env python3
"""Per-round beats for the XXXtreme Lightning Roulette campaign.

analyse.py DEVICE SESSION_DIR... > rounds.jsonl
Every time is in ms from the SPIN input of that round (commit). DOM beats come from the read-only
observer (page epoch clock); video beats from features.npz (screencast compositor stamps, same clock);
the outcome (ball, yellow lucky numbers, red chains, gold double strikes) from the round's GameResult
message, sanitized to those fields. Audio onsets come from audio.mka (null-sink monitor, packet clock).
"""
import json, sys, os
import numpy as np
sys.path.insert(0, os.path.dirname(__file__))
DEV = sys.argv[1]

def rel(x, t0): return None if x is None else round(x - t0, 1)
def opv(v): return None if v is None else float(v.split('@')[0])
def first(log, key, t0, t1, pred):
    for t, k, v in log:
        if k == key and t0 <= t <= t1 and pred(v): return t
    return None
def fade(log, key, t0, t1):
    s = [(t, opv(v)) for t, k, v in log if k == key and t0 <= t <= t1]
    ins = next((t for t, o in s if o and o > 0), None)
    ine = next((t for t, o in s if ins and t >= ins and o is not None and o >= 1.0), None)
    outs = next((t for t, o in s if ine and t > ine and (o is None or o < 1.0)), None)
    oute = next((t for t, o in s if outs and t >= outs and (o is None or o <= 0.0)), None)
    return ins, ine, outs, oute
def roles_change(log, t0, t1, role, present):
    for t, k, v in log:
        if k == 'roles' and t0 <= t <= t1 and ((role in (v or '').split(',')) == present): return t
    return None

def outcome(net, t0, t1):
    for x in net:
        if x.get('ws') == 'recv' and t0 - 500 <= x['t'] <= t1 and '"GameResult"' in (x.get('body') or ''):
            p = json.loads(x['body'])['payload']['details']; o = p['outcome']
            chains = o.get('luckyChains') or {}; splits = o.get('luckySplits') or {}
            chained = [n for v in chains.values() for n in v]
            yellow = [l for l in o.get('luckyNumbers') or [] if l['number'] not in chained]
            win = sum(q.get('payout') or 0 for q in p.get('payouts') or [])
            return {'t_msg': rel(x['t'], t0), 'number': int(o['balls'][0]['number']), 'lucky': [(int(l['number']), l['multiplier']) for l in o.get('luckyNumbers') or []],
                    'yellow_n': len(yellow), 'chains': {k: [int(n) for n in v] for k, v in chains.items()}, 'chain_n': len(chained), 'doubles': {k: v for k, v in splits.items()}, 'double_n': len(splits),
                    'payout_total': round(win, 2), 'stake_total': round(sum(q['amount'] for q in p.get('payouts') or []), 2)}
    return None

def planned(oc):
    """The reference's own XXXtreme timeline (bundle fb table, Timeline events in sequence, each
    starting at the previous event's end plus its delay) -> planned tombstone start in ms from the
    timeline start, and the total that sets the initial spin (plus kb: Normal 4 s, Fast 0 s)."""
    t = 0.0; end = 0.0
    def ev(dur, delay=0):
        nonlocal t, end
        s = end + delay; end = s + dur; return s
    ev(0)                            # CameraFocus (desktop)
    ev(1500); ev(500, -250); ev(0, -400); ev(1, 50)       # yellow gather, strike, highlight, multiplier
    nch = oc['chain_n']
    if nch:
        ev(1500); ev(0, -500)                              # before-chain delay, pre-chain sounds
        for i in range(nch):
            ev(400, 0 if i == 0 else -100); ev(0, -50); ev(400, -300)
    if oc['double_n']:
        ev(1500, 1500); ev(500, 250); ev(0, -300); ev(1, 50)
    tomb = ev(1, 200 if oc['double_n'] else 2000)
    return {'tombstones': round(tomb, 1), 'timeline_total': round(end, 1)}

def runs(ts, x, thr, t0, t1, minlen=3):
    sel = np.where((ts >= t0) & (ts <= t1))[0]; out = []; cur = None
    for i in sel:
        if x[i] > thr:
            if cur is None: cur = i
        elif cur is not None:
            if i - cur >= minlen: out.append((cur, i - 1))
            cur = None
    if cur is not None: out.append((cur, sel[-1]))
    return out

def widen(ts, e, a, z, frac=0.05):
    pk = e[a:z + 1].max(); lo = frac * pk
    while a > 0 and e[a - 1] > lo and ts[a] - ts[a - 1] < 150: a -= 1
    while z + 1 < len(e) and e[z + 1] > lo and ts[z + 1] - ts[z] < 150: z += 1
    return ts[max(a - 1, 0)], ts[z], float(pk)

def audio_onsets(d, t0, t1):
    af = f'{d}/audio.mka'
    if not os.path.exists(af) or os.path.getsize(af) < 10000: return None
    import audio_onsets as A
    return A.onsets(af, t0, t1)

def analyse(d):
    S = json.load(open(f'{d}/session.json')); log = S['obsLog']
    net = [json.loads(l) for l in open(f'{d}/net.private.jsonl')] if os.path.exists(f'{d}/net.private.jsonl') else []
    F = np.load(f'{d}/features.npz') if os.path.exists(f'{d}/features.npz') else None
    spins = [i['t'] for i in S['inputs'] if i['label'] == 'spin']
    out = []
    for k, t0 in enumerate(spins):
        t1 = spins[k + 1] - 50 if k + 1 < len(spins) else t0 + 60000
        meta = next((r for r in S['rounds'] if r.get('spin') == t0), {})
        if meta.get('error'): continue
        res = first(log, 'win', t0 + 500, t1, lambda v: v is not None)
        if res is None: continue
        gone = first(log, 'win', res, t1, lambda v: v is None)
        r = {'session': d.rstrip('/').split('/')[-1], 'device': DEV, 'speed': S['speed'], 'round': k + 1, 'outcome_dom': 'win' if 'YOU WIN' in (meta.get('win') or '') else 'loss', 'recent': meta.get('recent')}
        oc = outcome(net, t0, res); r['outcome'] = oc
        if oc: r['planned'] = planned(oc)
        b = {'result': res, 'bets_open': gone}
        b['hud_hidden'] = roles_change(log, t0, res, 'bottom-right-corner' if DEV == 'desktop' else 'balance-label-one-line', False)
        b['hud_back'] = roles_change(log, b['hud_hidden'] or t0, t1, 'bottom-right-corner' if DEV == 'desktop' else 'balance-label-one-line', True) if b['hud_hidden'] else None
        b['credit'] = first(log, 'balance', res - 2000, res + 3000, lambda v: True) if r['outcome_dom'] == 'win' else None
        ri = fade(log, 'op:rebet-repeat', res - 50, t1)
        b['rebet_in_start'], b['rebet_in_end'], b['rebet_out_start'], b['rebet_out_end'] = ri
        b['spin_tooltip'] = first(log, 'tooltip', (gone or res), t1, lambda v: bool(v))
        if F is not None:
            ts = F['ts']; ea = F['e_all']; eb = F['e_band']; vf = F['v_felt']
            pre = (ts > t0 - 600) & (ts < t0)
            base = float(np.median(vf[pre])) if pre.any() else 0.0
            i = np.where((ts > t0) & (ts < t0 + 4000) & (vf > base + 0.03))[0]
            if len(i): b['gather_visible'] = ts[i[0]]
            mv = []
            thr, pkmin = (3.0, 5.0) if DEV == 'desktop' else (8.0, 15.0)  # phone: lightning flashes on the flat board reach e_all 7
            for a, z in runs(ts, ea, thr, t0, t1):
                s_, e_, pk = widen(ts, ea, a, z)
                if pk < pkmin: continue
                if mv and s_ - mv[-1][1] < 80: mv[-1] = (mv[-1][0], max(e_, mv[-1][1]), max(pk, mv[-1][2]))
                else: mv.append((s_, e_, pk))
            r['camera_moves'] = [(rel(a, t0), rel(z, t0), round(p, 1)) for a, z, p in mv]
            pre_res = [m for m in mv if m[0] < res - 300]
            if pre_res: b['cam_out_start'], b['cam_out_end'] = pre_res[0][0], pre_res[0][1]
            post = [m for m in mv if m[0] >= res - 300]
            if post: b['cam_back_start'], b['cam_back_end'] = post[-1][0], post[-1][1]
            if len(post) > 1: b['cam_payout_start'], b['cam_payout_end'] = post[0][0], post[0][1]
            settle = (b.get('cam_out_end') or t0) + 250
            tb = [x for x in runs(ts, eb - 0.6 * ea, 0.8, settle, res - 500, 2)] if DEV == 'desktop' else []  # phone tombstones arrive with the camera move
            if tb: b['tombstones_rise_start'] = ts[tb[0][0]]; b['tombstones_rise_end'] = ts[tb[-1][1]]
        r['beats'] = {k2: rel(v, t0) for k2, v in b.items()}
        on = audio_onsets(d, t0 - 300, (gone or res) + 3000)
        if on is not None: r['audio'] = on
        r['t0'] = t0
        out.append(r)
    return out

if __name__ == '__main__':
    for d in sys.argv[2:]:
        for r in analyse(d): print(json.dumps(r))
