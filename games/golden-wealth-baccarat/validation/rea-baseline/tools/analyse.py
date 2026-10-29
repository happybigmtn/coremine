"""Golden Wealth Baccarat: per-round DOM and websocket beats from a rounds.mjs session.

usage: analyse.py RAW_DIR SESSION_NAME... > rounds.jsonl
Anchor 'commit' is the client's own PlayGame frame (sent when the DEAL handler runs), as observed by CDP.
Every beat is in ms from commit unless its name ends in _dur. Nothing here reads pixels (see video.py).
"""
import json, sys, os, re

def money(s):
    if not s: return None
    m = re.sub(r'[^0-9.]', '', s)
    return float(m) if m else None

def op(v):
    if v is None: return None
    return float(v.split('@')[0])

def main(raw, names):
    for name in names:
        s = json.load(open(os.path.join(raw, name, 'session.json')))
        log = s['obsLog']; ws = s['ws']
        dev = s['device']; muted = any(i.get('label') == 'music-muted' and i.get('muted') for i in s['inputs'])
        commits = [w['t'] for w in ws if w['type'] == 'PlayGame' and w['dir'] == 'sent']
        for i, r in enumerate(s['rounds']):
            if r.get('error'): continue
            c = next((t for t in commits if t >= r['deal'] - 200), None)
            if c is None: continue
            nxt = next((t for t in commits if t > c + 1000), float('inf'))
            end = min(nxt - 2500, c + 40000)
            L = [(t - c, k, v) for t, k, v in log if c - 50 <= t <= end]
            W = [w for w in ws if c - 50 <= w['t'] <= end]
            b = {}
            def first(pred, after=0):
                for t, k, v in L:
                    if t >= after and pred(k, v): return round(t)
                return None
            b['input_to_commit'] = round(c - r['deal'])
            gr = next((w for w in W if w['type'] == 'GameResult'), None)
            b['server_result'] = round(gr['t'] - c) if gr else None
            b['hud_out_start'] = first(lambda k, v: k == 'op:chip-stack-wrapper' and (op(v) or 0) < 0.99)
            b['hud_out_end'] = first(lambda k, v: k == 'op:chip-stack-wrapper' and (v is None or op(v) <= 0.01))
            b['fee_banner_out_start'] = first(lambda k, v: k == 'op:golden-fee' and v is not None and op(v) < 0.99)
            b['fee_banner_out_end'] = first(lambda k, v: k == 'op:golden-fee' and v is None)
            b['roads_out_end'] = first(lambda k, v: k == 'op:roads-layout' and v is None)
            b['result'] = first(lambda k, v: k == 'win' and v)
            if b['result'] is not None:
                b['result_out'] = first(lambda k, v: k == 'win' and not v, b['result'])
                b['last_win_title'] = first(lambda k, v: k == 'totalTitle' and v and 'WIN' in v.upper(), b['result'] - 100)
                b['credit'] = first(lambda k, v: k == 'balance', b['result'] - 3000)
                b['rebet_label'] = first(lambda k, v: k == 'spin' and v == 'REBET', b['result'])
                b['hud_in_start'] = first(lambda k, v: k == 'op:chip-stack-wrapper' and v is not None and op(v) > 0.01, b['result'])
                b['hud_in_end'] = first(lambda k, v: k == 'op:chip-stack-wrapper' and v is not None and op(v) >= 0.99, b['result'])
                b['fee_banner_in'] = first(lambda k, v: k == 'op:golden-fee' and v is not None, b['result'])
                b['popup_bubble'] = first(lambda k, v: k == 'op:popup-bubble' and v is not None and op(v) > 0.05)
            for typ, act in [('CLIENT_BET_ACCEPTED', None), ('CLIENT_BALANCE_UPDATED', None), ('CLIENT_GAME_ACTION', 'BetsOpened')]:
                w = next((w for w in W if w['type'] == typ and (act is None or w.get('action') == act) and w['t'] > c + 500), None)
                b[{'CLIENT_BET_ACCEPTED': 'client_bet_accepted', 'CLIENT_BALANCE_UPDATED': 'client_balance_updated', 'CLIENT_GAME_ACTION': 'bets_open'}[typ]] = round(w['t'] - c) if w else None
            for a, z, n in [('hud_out_start', 'hud_out_end', 'hud_out_dur'), ('fee_banner_out_start', 'fee_banner_out_end', 'fee_banner_out_dur'), ('result', 'result_out', 'result_banner_dur'), ('hud_in_start', 'hud_in_end', 'hud_in_dur')]:
                if b.get(a) is not None and b.get(z) is not None: b[n] = b[z] - b[a]
            res = (r.get('result') or {}).get('result') or {}
            cards = res.get('cardsDealt', {})
            gold = {g['card']: g['value'] for g in res.get('lightningMultipliers', {}).get('cards', [])}
            pc = [cards[k]['card'] for k in ('P1', 'P2', 'P3') if k in cards]
            bc = [cards[k]['card'] for k in ('B1', 'B2', 'B3') if k in cards]
            pm = [gold[x] for x in pc if x in gold]; bm = [gold[x] for x in bc if x in gold]
            rec = {'session': name, 'device': dev, 'speed': 'normal', 'music_muted': muted, 'round': r['round'], 'commit_epoch': c,
                   'winner': res.get('winner'), 'natural': res.get('natural'), 'player_cards': pc, 'banker_cards': bc,
                   'player_score': res.get('playerScore'), 'banker_score': res.get('bankerScore'), 'player_pair': res.get('playerPair'), 'banker_pair': res.get('bankerPair'),
                   'golden': gold, 'player_matches': pm, 'banker_matches': bm,
                   'cards_dealt': len(pc) + len(bc), 'payouts': (r.get('result') or {}).get('payouts'),
                   'win_type': (r.get('result') or {}).get('winType'), 'banner_text': r.get('win'),
                   'balance_before': money(r.get('balanceBefore')), 'balance_after': money(r.get('balanceAfter')), 'beats': b}
            print(json.dumps(rec))

if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2:])
