#!/usr/bin/env python3
"""analyse.py SESSION_DIR -> one JSON line per round with DOM, WebSocket and input beats (ms).
Anchors: commit = the DEAL input; game = first 'Game' WebSocket message after it; resolved = 'Resolved' message;
result = first visible winning message or, without one, the bets-open beat. Read-only on the captures."""
import json, sys, re
d = sys.argv[1]
S = json.load(open(f'{d}/session.json'))
W = json.load(open(f'{d}/ws.json'))
# de-duplicate WebSocket frames seen on two CDP sessions (same direction, length and CDP timestamp)
seen = set(); ws = []
for e in sorted(W, key=lambda e: e['t']):
    k = (e['dir'], e['len'], round(e.get('ts') or 0, 4))
    if k in seen: continue
    seen.add(k); ws.append(e)
obs = sorted(S['obsLog'], key=lambda x: x[0])
inputs = S['inputs']
def series(key):
    return [(t, v) for t, k, v in obs if k == key]
status = series('status'); buttons = series('buttons'); scores = series('scores'); win = series('win'); bal = series('balance'); total = series('total'); spin = series('spin')
def first(ser, t0, t1, pred):
    for t, v in ser:
        if t0 <= t < t1 and pred(v): return t
    return None
def all_(ser, t0, t1, pred=lambda v: True):
    return [(t, v) for t, v in ser if t0 <= t < t1 and pred(v)]
def parse_scores(v):
    out = []
    for x in (v or '').split():
        val, xy = x.split('@'); px, py = map(int, xy.split(','))
        out.append((val, px, py))
    return out
def score_values(v):
    """The score texts alone: a badge that moves (the camera) keeps its value (BJ-19 C3)."""
    return tuple(x[0] for x in parse_scores(v))
bpos = [(t, v) for t, k, v in obs if k == 'bpos']
def badge_moves(t0, t1):
    """Camera moves seen through the DOM score badges (projected from 3D): runs where some badge moves faster
    than 60 px/s (idle camera sway is under 15 px/s), joined across gaps under 150 ms, kept when >= 250 ms."""
    pts = []
    for t, v in bpos:
        if t0 <= t < t1:
            pts.append((t, [tuple(map(int, x.split(','))) for x in (v or '').split()]))
    runs = []; cur = None
    for (ta, a), (tb, b) in zip(pts, pts[1:]):
        if not a or len(a) != len(b) or tb - ta <= 0: continue
        dpx = max(abs(p[0] - q[0]) + abs(p[1] - q[1]) + abs(p[2] - q[2]) for p, q in zip(a, b))
        if dpx / (tb - ta) * 1000 > 60:
            if cur and ta - cur[1] < 150: cur[1] = tb; cur[2] += dpx
            else:
                if cur: runs.append(cur)
                cur = [ta, tb, dpx]
    if cur: runs.append(cur)
    return [r for r in runs if r[1] - r[0] >= 250]
rounds = S['rounds']
for i, r in enumerate(rounds):
    if r.get('error') or 'deal' not in r: continue
    c = r['deal']; end = rounds[i + 1].get('deal', c + 120000) if i + 1 < len(rounds) and rounds[i + 1].get('deal') else c + 120000
    end = min(end, (r.get('bettingAgain') or c + 120000) + 6000)
    rec = {'session': d.rstrip('/').split('/')[-1], 'round': r['round'], 'profile': S['profile'], 'flags': S['flags'], 'decisions': [x['a'] for x in r['decisions']]}
    B = {}
    def put(k, t, base=c):
        if t is not None: B[k] = round(t - base)
    wsr = [e for e in ws if c - 200 <= e['t'] < end]
    pb = next((e for e in wsr if e['dir'] == 'out' and e['type'] == 'PlaceBets'), None)
    gm = next((e for e in wsr if e['dir'] == 'in' and e['type'] == 'Game'), None)
    rs = next((e for e in wsr if e['dir'] == 'in' and e['type'] == 'Resolved'), None)
    put('placebets_sent', pb and pb['t']); put('game_received', gm and gm['t']); put('resolved_received', rs and rs['t'])
    # cards and outcome from public messages
    if gm:
        p = gm['msg']['payload']['details']['payload']
        rec['dealer_up'] = p['dealerCards']['first']['card']
        rec['insurance_proposed'] = p['dealerCards'].get('insuranceProposed')
        try: rec['player_cards'] = [[c_['card'] for c_ in h.get('cards', [])] for s_ in p.get('seat', []) for h in s_.get('hands', [])]
        except Exception: pass
        rec['offer'] = p.get('active') and p['active']['hands'][0].get('decisionOffer')
    if rs:
        rp = rs['msg']['payload']['details']
        dc = rp['resolvedPayload']['dealerCards']
        rec['dealer_cards'] = [dc['first']['card']] + ([dc['hidden']['card']] if isinstance(dc.get('hidden'), dict) else []) + [x['card'] for x in dc.get('rest', [])]
        rec['dealer_has_bj'] = dc.get('dealerHasBlackjack')
        try:
            rec['outcomes'] = [h.get('status') for s_ in rp['resolvedPayload']['seatCards'] for h in s_.get('hands', [])]
        except Exception: pass
    dm = [e for e in wsr if e['dir'] == 'in' and e['type'] == 'DecisionMaking']
    md = [e for e in wsr if e['dir'] == 'out' and e['type'] in ('MakeDecision', 'MakeInsurance')]
    # DOM beats
    put('bets_closed', first(status, c, end, lambda v: 'PLACE YOUR BETS' not in (v or '')))
    put('first_score', first(scores, c, end, lambda v: bool(v)))
    put('first_prompt', first(status, c, end, lambda v: 'DECISION' in (v or '')))
    put('insurance_prompt', first(status, c, end, lambda v: bool(re.search('INSURANCE|EVEN MONEY', v or '', re.I))))
    put('peek_message', first(status, c, end, lambda v: 'HAVE BLACKJACK' in (v or '') or 'HAS BLACKJACK' in (v or '')))
    pk = first(status, c, end, lambda v: 'HAVE BLACKJACK' in (v or '') or 'HAS BLACKJACK' in (v or ''))
    if pk:
        rec['peek_text'] = next(v for t, v in status if t == pk)
        put('peek_message_end', first(status, pk + 1, end, lambda v: 'BLACKJACK' not in (v or '')))
    # card landings: every change of the score set before the first prompt (initial deal)
    fp = first(status, c, end, lambda v: 'DECISION' in (v or '') or bool(re.search('INSURANCE', v or '', re.I)))
    sc = all_(scores, c, fp or end)
    vals = []; prev = None
    for t, v in sc:
        key = tuple(x[0] for x in parse_scores(v))
        if key != prev: vals.append((round(t - c), list(key))); prev = key
    rec['initial_score_changes'] = vals
    # decisions: input -> prompt drop -> server reply -> next prompt / score change
    dec = []
    for x in r['decisions']:
        t = x.get('t')
        if not t: continue
        e = {'a': x['a'], 'at': round(t - c)}
        drop = first(buttons, t, end, lambda v: not re.search(r'\bHIT\b|\bYES\b', v or ''))
        e['prompt_drop'] = drop and round(drop - t)
        b0 = [v for tt, v in buttons if tt <= t]; b0 = b0[-1] if b0 else None
        chg = first(buttons, t, end, lambda v: v != b0)
        e['prompt_change'] = chg and round(chg - t)
        out = next((m for m in md if m['t'] >= t - 50), None)
        e['sent'] = out and round(out['t'] - t)
        rep = next((m for m in wsr if m['dir'] == 'in' and m['type'] in ('DecisionMaking', 'Resolved') and m['t'] >= t), None)
        e['reply'] = rep and round(rep['t'] - t); e['reply_type'] = rep and rep['type']
        nxt = first(status, t + 300, end, lambda v: 'DECISION' in (v or ''))
        e['next_prompt'] = nxt and round(nxt - t)
        # a card landing changes a score text; a badge that only moves is camera data (badge_moves)
        s0 = [v for tt, v in scores if tt <= t]; s0 = score_values(s0[-1]) if s0 else None
        sch = first(scores, t, end, lambda v: score_values(v) != s0)
        e['score_change'] = sch and round(sch - t)
        dec.append(e)
    rec['decision_beats'] = dec
    last = max([x['t'] for x in r['decisions'] if x.get('t')] or [c])
    # dealer play after the final decision (or after the deal when no decision was asked)
    after = rs['t'] if rs else last
    ds = all_(scores, after - 100, end)
    dealer_changes = []; prev = None
    # The log records changes only: seed with the dealer's latest state before resolution (this
    # round's up card, however long it stood still), marked as the baseline (BJ-19 C4).
    dealer_of = lambda v: min(parse_scores(v), key=lambda x: x[2])[0]
    prior = [(t, v) for t, v in all_(scores, c, after - 100) if parse_scores(v) and dealer_of(v) != '0']
    if prior:
        t, v = prior[-1]; prev = dealer_of(v)
        dealer_changes.append((round(t - (rs['t'] if rs else c)), prev, 'baseline'))
    for t, v in ds:
        ps = parse_scores(v)
        if not ps: continue
        dealer = min(ps, key=lambda x: x[2])[0]
        if dealer != prev: dealer_changes.append((round(t - (rs['t'] if rs else c)), dealer)); prev = dealer
    rec['dealer_score_changes_from_resolved'] = dealer_changes
    put('win_message_in', first(win, after, end, lambda v: bool(v)))
    wi = first(win, after, end, lambda v: bool(v))
    if wi:
        rec['win_text'] = next(v for t, v in win if t == wi)
        put('win_message_out', first(win, wi + 1, end, lambda v: not v))
    put('balance_credit', first(bal, after, end, lambda v: True))
    put('rebet_shown', first(spin, after, end, lambda v: v == 'REBET'))
    put('bets_open', first(status, after, end, lambda v: 'PLACE YOUR BETS' in (v or '')))
    put('scores_cleared', first(scores, after, end, lambda v: not v))
    if rs:
        for k in ['win_message_in', 'win_message_out', 'balance_credit', 'rebet_shown', 'bets_open', 'scores_cleared']:
            if k in B: B[k + '@resolved'] = B[k] - B['resolved_received']
    if dec:
        lt = max(x['t'] for x in r['decisions'] if x.get('t'))
        B['resolved_after_last_decision'] = round(rs['t'] - lt) if rs else None
    rec['badge_moves'] = [[round(a - c), round(b - a), px] for a, b, px in badge_moves(c, end)]
    ft = [t for t in S['frameTimes'] if c <= t < end]
    gaps = sorted(b - a for a, b in zip(ft, ft[1:]))
    rec['frame_gap_ms'] = {'n': len(gaps), 'p50': round(gaps[len(gaps) // 2], 1) if gaps else None, 'p95': round(gaps[int(len(gaps) * .95)], 1) if gaps else None, 'max': round(gaps[-1], 1) if gaps else None}
    rec['beats'] = B
    print(json.dumps(rec))
