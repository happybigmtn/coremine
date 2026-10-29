#!/usr/bin/env python3
"""analyse.py SESSION_DIR... -> one JSON record per round on stdout (JSON lines).

DOM beats per round, measured from the PLAY input (the companion's input log), from the read-only
observer log, plus websocket timing and the round's outcome reconstructed from the GameResult message
(initial game plus ordered JSON patches, applied here exactly in order). Every time is milliseconds
after the PLAY input. Card numbers and ids are not emitted; only counts, drawn order and multipliers.
"""
import json, re, sys, os, statistics


def apply_patch(doc, patches):
    for p in patches:
        parts = [x.replace('~1', '/').replace('~0', '~') for x in p['path'].split('/')[1:]]
        cur = doc
        for k in parts[:-1]:
            cur = cur[int(k)] if isinstance(cur, list) else cur.setdefault(k, {})
        last = parts[-1]
        if p['op'] in ('add', 'replace'):
            if isinstance(cur, list):
                if last == '-':
                    cur.append(p['value'])
                elif p['op'] == 'add':
                    cur.insert(int(last), p['value'])
                else:
                    cur[int(last)] = p['value']
            else:
                cur[last] = p['value']
        elif p['op'] == 'remove':
            if isinstance(cur, list):
                del cur[int(last)]
            else:
                cur.pop(last, None)
    return doc


def outcome(body):
    j = json.loads(body)['payload']['details']
    root = {'game': j['game']}
    for step in j['patches']:
        apply_patch(root, step if isinstance(step, list) else [step])
    g = root['game']
    pl = g.get('player', {})
    pbs = g.get('powerBalls') or []
    cards = pl.get('cards', [])
    lines = [len(c.get('winCombinations') or []) for c in cards]
    return {
        'phase_final': g.get('phase'),
        'drawn': list(g.get('drawnBalls') or []),
        'mega_balls': [{'ball': b.get('ball'), 'multiplier': b.get('multiplier')} for b in pbs],
        'cards': len(cards), 'card_value': pl.get('betAmount'), 'total_bet': pl.get('totalBet'),
        'win': pl.get('winAmount'), 'winning_cards': sum(1 for c in cards if (c.get('winAmount') or 0) > 0),
        'max_lines_on_a_card': max(lines) if lines else 0, 'total_lines': sum(lines),
        'payout_limit_reached': pl.get('payoutLimitReached'), 'patches': len(j['patches']),
    }


def opv(v):
    if v is None:
        return 0.0
    return float(v.split('@')[0])


def first(log, t0, t1, key, pred):
    for t, k, v in log:
        if t0 <= t <= t1 and k == key and pred(v):
            return t
    return None


def speed_confirmed(s):
    """True only when the session read back its requested rate (rounds.mjs `speedConfirmed`; for an older
    session, its speed-set note's "icons|radios" readback: every indicator must show the rate)."""
    if 'speedConfirmed' in s:
        return s['speedConfirmed'] is True
    note = next((e for e in s.get('inputs', []) if e.get('label') == 'speed-set'), None)
    if not note or 'speedIcon' not in note:
        return False
    icons, _, radios = note['speedIcon'].partition('|')
    seen = [x.replace('speed-icon-', '') for x in icons.split(',') if x] + [x for x in radios.split(',') if x]
    return bool(seen) and all(x == s['speed'] for x in seen)


def analyse(sdir):
    s = json.load(open(os.path.join(sdir, 'session.json')))
    wsp = [json.loads(x) for x in open(os.path.join(sdir, 'ws.private.jsonl')) if x.strip()] if os.path.exists(os.path.join(sdir, 'ws.private.jsonl')) else []
    log = sorted(s['obsLog'], key=lambda x: x[0])
    ft = sorted(s['frameTimes'])
    confirmed = speed_confirmed(s)
    rounds = [r for r in s['rounds'] if 'play' in r and not r.get('error')]
    out = []
    for i, r in enumerate(rounds):
        t0 = r['play']
        t_end = rounds[i + 1]['buy'] if i + 1 < len(rounds) else t0 + 300000
        rel = lambda t: None if t is None else round(t - t0, 1)
        b = {}
        b['panel_hidden'] = first(log, t0, t_end, 'op:bet-panel', lambda v: opv(v) < 0.05)
        for k in range(1, 21):
            b[f'ball_{k}'] = first(log, t0, t_end, 'drawn', lambda v, k=k: v is not None and v >= k)
        b['mega_header'] = first(log, t0, t_end, 'ballsHead', lambda v: v == 'Mega Ball')
        b['mega_counter_start'] = first(log, t0, t_end, 'powerBall', lambda v: bool(v) and re.fullmatch(r'\d+x', v) is not None)
        b['mega_ball_number_1'] = first(log, t0, t_end, 'powerBall', lambda v: bool(v) and re.fullmatch(r'\d+x \d+', v) is not None)
        # a second Mega Ball restarts the HUD counter at 1x after the first number, then shows its own number
        b['mega_counter_start_2'] = first(log, (b['mega_ball_number_1'] or t_end) + 1, t_end, 'powerBall', lambda v: v == '1x')
        b['mega_ball_number_2'] = first(log, (b['mega_counter_start_2'] or t_end) + 1, t_end, 'powerBall', lambda v: bool(v) and re.fullmatch(r'\d+x \d+', v) is not None)
        b['mega_last_number'] = b['mega_ball_number_2'] or b['mega_ball_number_1']
        b['balance_settled'] = first(log, t0 + 500, t_end, 'balance', lambda v: v is not None and v != r.get('balanceBefore'))
        b['last_win_label'] = first(log, t0, t_end, 'totalTitle', lambda v: v == 'LAST WIN')
        b['result_tile_in'] = first(log, t0, t_end, 'op:game-result', lambda v: opv(v) > 0.05)
        b['result_tile_full'] = first(log, t0, t_end, 'op:game-result', lambda v: opv(v) >= 0.95)
        b['win_message_full'] = first(log, t0, t_end, 'op:win-message', lambda v: opv(v) >= 0.95)
        b['card_glow_in'] = first(log, t0, t_end, 'op:card-glow-effect', lambda v: opv(v) > 0.05)
        b['result_tile_gone'] = first(log, (b['result_tile_full'] or t0), t_end, 'op:game-result', lambda v: opv(v) < 0.05)
        b['bets_reopen'] = first(log, (b['ball_20'] or t0), t_end, 'op:bet-panel', lambda v: opv(v) >= 0.95)
        b['total_win_first'] = first(log, t0, t_end, 'totalWin', lambda v: bool(v))
        texts = {}
        for t, k, v in log:
            if t0 <= t <= t_end and k in ('winMessage', 'gameResult', 'badge') and v and k not in texts:
                texts[k] = v
        ws = [w for w in s['wsLog'] if t0 - 2000 <= w['t'] <= t_end]
        st = next((w['t'] for w in ws if w['dir'] == 'sent' and w['type'] in ('StartGame', 'RepeatAndStartGame') and w['t'] >= t0 - 50), None)
        gr = next((w['t'] for w in ws if w['dir'] == 'recv' and w['type'] == 'GameResult' and w['t'] >= t0 - 50), None)
        oc = None
        for w in wsp:
            if w['type'] == 'GameResult' and gr is not None and abs(w['t'] - gr) < 1:
                oc = outcome(w['body'])
        fts = [x for x in ft if t0 <= x <= (b['bets_reopen'] or t0 + 60000)]
        d = [b2 - a for a, b2 in zip(fts, fts[1:])]
        rec = {
            'session': os.path.basename(sdir), 'round': r['round'], 'speed': s['speed'], 'speed_confirmed': confirmed, 'device': s['device'],
            'bundle': r['bundle'], 'book': r.get('book'), 'buy_to_play_ms': round(t0 - r['buy'], 1),
            'ws_start_sent': rel(st), 'ws_game_result': rel(gr),
            'beats': {k: rel(v) for k, v in b.items()}, 'texts': texts, 'outcome': oc,
            'frame_ms': {'p50': round(statistics.median(d), 2), 'p95': round(sorted(d)[int(.95 * len(d))], 2), 'max': round(max(d), 1), 'n': len(d)} if d else None,
        }
        bb = rec['beats']
        if bb['ball_1'] is not None:
            rec['ball_intervals'] = [None if (bb[f'ball_{k}'] is None or bb[f'ball_{k-1}'] is None) else round(bb[f'ball_{k}'] - bb[f'ball_{k-1}'], 1) for k in range(2, 21)]
        out.append(rec)
    return out


if __name__ == '__main__':
    for sdir in sys.argv[1:]:
        for rec in analyse(sdir):
            print(json.dumps(rec))
