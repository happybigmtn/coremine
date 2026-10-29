# python3 analyse.py SESSION_DIR... > rounds.jsonl
# Per-round beats of First Person Lightning Blackjack from this campaign's private captures:
# the read-only DOM observer log, the input log and the sanitized WebSocket summary (session.json).
# Every time is in ms. Anchors: the DEAL click (input), the server's Game / DecisionMaking / Resolved
# messages (arrival at the browser), and DOM changes stamped on the game's own animation frames.
import json, sys, re, os, statistics

NUM = re.compile(r'^\d+(/\d+)?$')


def parse_hands(v):
    out = []
    for i, x in enumerate([x for x in (v or '').split(' | ') if x]):
        txt, rest = x.split('@', 1)
        pos, op = rest.split(':')
        top, left = pos.split(',')
        out.append({'i': i, 't': txt, 'top': int(top), 'left': int(left)})
    return out


def status_list(v):
    out = []
    for x in [x for x in (v or '').split(' | ') if x]:
        txt, op = x.rsplit('@', 1)
        if float(op) >= 0.5:
            out.append(txt)
    return out


def enabled(v):
    return [d.split('@')[0] for d in (v or '').split(',') if d and '(x)' not in d and float(d.split('@')[1]) >= 0.9]


def frame_quality(ft):
    d = sorted(b - a for a, b in zip(ft, ft[1:]) if b - a < 2000)
    if not d:
        return None
    q = lambda p: d[min(len(d) - 1, int(p * len(d)))]
    return {'n': len(d), 'p50': round(q(.5), 1), 'p90': round(q(.9), 1), 'p99': round(q(.99), 1)}


def analyse(sdir):
    S = json.load(open(os.path.join(sdir, 'session.json')))
    log = S['obsLog']; ws = S['ws']; inputs = S['inputs']
    sess = os.path.basename(sdir.rstrip('/'))
    fq = frame_quality(S['frameTimes'])
    # rounds are cut from the client's own event log (sent over the socket as it happens):
    # CLIENT_PRESSED_DEAL starts a round; the next CLIENT_PRESSED_REBET / CLIENT_BET_CHIP / deal ends it
    deals = [w['t'] for w in ws if w['dir'] == 'out' and w['type'] == 'CLIENT_PRESSED_DEAL']
    # (a split or double also logs CLIENT_BET_CHIP, so chips do not end a round)
    starts_next = [w['t'] for w in ws if w['dir'] == 'out' and w['type'] in ('CLIENT_PRESSED_REBET', 'CLIENT_PRESSED_DEAL')]
    out = []
    for ri, t0 in enumerate(deals):
        t_end = next((t for t in starts_next if t > t0 + 500), t0 + 60000)
        t_end = min(t_end, t0 + 90000)
        R = {'round': ri + 1}
        L = [e for e in log if t0 - 50 <= e[0] < t_end]
        W = [w for w in ws if t0 - 50 <= w['t'] < t_end and w['dir'] == 'in' and w['type'] in ('Game', 'DecisionMaking', 'Resolved')]
        C = [w for w in ws if t0 - 50 <= w['t'] < t_end and w['dir'] == 'out' and w['type'] and w['type'].startswith('CLIENT_')]
        I = [i for i in inputs if t0 - 50 <= i['t'] < t_end]
        rec = {'session': sess, 'round': R['round'], 'device': S['device'], 't0': t0, 'frame_ms': fq, 'anchor': 'CLIENT_PRESSED_DEAL'}
        game = next((w for w in W if w['type'] == 'Game'), None)
        resolved = next((w for w in W if w['type'] == 'Resolved'), None)
        if not game:
            rec['error'] = 'no Game message'; out.append(rec); continue
        rec['game_ms'] = round(game['t'] - t0)
        gs = game.get('sum') or {}
        rec['player_cards'] = [h['cards'] for h in gs.get('hands', [])]
        rec['dealer_up'] = (gs.get('dealer') or {}).get('first')
        rec['insurance_offered'] = bool((gs.get('dealer') or {}).get('ins'))
        rec['offer0'] = (gs.get('hands') or [{}])[0].get('offer')
        rec['lightning_in'] = gs.get('lightning')
        if resolved:
            rs = resolved.get('sum') or {}
            rec['resolved_ms'] = round(resolved['t'] - t0)
            rec['final_hands'] = [(h['cards'], h['status'], h['made']) for h in rs.get('hands', [])]
            d = rs.get('dealer') or {}
            rec['dealer_final'] = [d.get('first'), d.get('hidden')] + (d.get('rest') or [])
            rec['payouts'] = rs.get('payouts')
            rec['lightning_out'] = rs.get('lightning')
            rec['insurance_won'] = rs.get('insuranceWon')
        # --- hand-marker score events
        prev = {}; events = []; cleared = None; first_marker = None
        for t, k, v in L:
            if k != 'hands':
                continue
            hs = parse_hands(v)
            if hs and first_marker is None:
                first_marker = t
            if not hs:
                if prev and cleared is None and any(not NUM.match(x) for x in prev.values()):
                    cleared = t
                prev = {}; continue
            dealer_i = None
            if len(hs) >= 2:
                m = min(hs, key=lambda h: h['top'])
                others = [h['top'] for h in hs if h is not m]
                if others and min(others) - m['top'] > 80:
                    dealer_i = m['i']
            for h in hs:
                old = prev.get(h['i'])
                if h['t'] != old and h['t'] not in ('0', ''):
                    events.append({'t': t, 'who': 'dealer' if h['i'] == dealer_i else 'player', 'i': h['i'], 'old': old, 'new': h['t']})
            prev = {h['i']: h['t'] for h in hs}
        rec['marker_first_ms'] = round(first_marker - t0) if first_marker else None
        pe = [e for e in events if e['who'] == 'player' and NUM.match(e['new'])]
        de = [e for e in events if e['who'] == 'dealer' and NUM.match(e['new'])]
        res = [e for e in events if e['who'] == 'player' and not NUM.match(e['new'])]
        # opening deal: P1, D1, P2 (the hole card shows no total)
        p1 = pe[0]['t'] if pe else None
        d1 = de[0]['t'] if de else None
        p2 = pe[1]['t'] if len(pe) > 1 and pe[1]['i'] == pe[0]['i'] else None
        # the dealer's first total can be seen first on the marker created for the dealer (single marker)
        beats = {}
        def put(name, a, b):
            if a is not None and b is not None:
                beats[name] = round(b - a)
        put('deal_press_to_game', t0, game['t'])
        put('game_to_p1', game['t'], p1); put('p1_to_d1', p1, d1); put('d1_to_p2', d1, p2)
        put('deal_press_to_p1', t0, p1)
        # status intervals
        st_on = {}; intervals = []
        for t, k, v in L:
            if k != 'status':
                continue
            cur = set(status_list(v))
            for s in cur - set(st_on):
                st_on[s] = t
            for s in set(st_on) - cur:
                intervals.append((s, st_on.pop(s), t))
        for s, a in st_on.items():
            intervals.append((s, a, None))
        rec['status'] = [(s, round(a - t0), round(b - t0) if b else None) for s, a, b in intervals]
        # decision prompts: enabled sets over time
        prompts = []; last = None
        for t, k, v in L:
            if k != 'decisions':
                continue
            en = enabled(v)
            if en and en != last:
                prompts.append((t, en))
            last = en
        clicks = []
        for w in C:
            m = (w.get('sum') or {}).get('msg') or {}
            if w['type'] == 'CLIENT_PRESSED_BJ_DECISION':
                clicks.append({'t': w['t'], 'label': 'role:' + str(m.get('decision', '')).lower().replace('doubledown', 'double')})
            elif w['type'] == 'CLIENT_BJ_PRESSED_INSURANCE':
                clicks.append({'t': w['t'], 'label': 'role:' + ('yes' if str(m.get('option', '')).lower() == 'yes' else 'no')})
        offers = [w['t'] for w in C if w['type'] in ('CLIENT_RECEIVED_BJ_DECISION_OFFER', 'CLIENT_RECEIVED_BJ_INSURANCE_OFFER')]
        rec['client_offer_ms'] = [round(t - t0) for t in offers]
        rec['decisions'] = []
        first_prompt = prompts[0][0] if prompts else None
        put('p2_to_first_prompt', p2, first_prompt)
        put('game_to_first_prompt', game['t'], first_prompt)
        if prompts:
            rec['first_prompt_kind'] = 'insurance' if set(prompts[0][1]) & {'yes', 'no'} else 'decision'
        for c in clicks:
            d = c['label'][5:]
            reply = next((w for w in W if w['t'] > c['t'] and w['type'] in ('DecisionMaking', 'Resolved')), None)
            nxt_land = next((e for e in pe if e['t'] > c['t']), None)
            nxt_prompt = next((p for p in prompts if p[0] > c['t']), None)
            dec = {'d': d, 'click_ms': round(c['t'] - t0)}
            if reply:
                dec['click_to_reply'] = round(reply['t'] - c['t']); dec['reply'] = reply['type']
            split_round = any(x['label'] == 'role:split' for x in clicks)
            dec['in_split_round'] = split_round
            if d in ('hit', 'double') and nxt_land and reply and not split_round:
                dec['reply_to_land'] = round(nxt_land['t'] - reply['t'])
                if nxt_prompt and reply['type'] == 'DecisionMaking':
                    dec['land_to_prompt'] = round(nxt_prompt[0] - nxt_land['t'])
            if d == 'split' and reply:
                lands = [e for e in pe if e['t'] > c['t']][:3]
                dec['split_lands'] = [round(e['t'] - reply['t']) for e in lands]
                if nxt_prompt:
                    dec['reply_to_prompt'] = round(nxt_prompt[0] - reply['t'])
            if d in ('yes', 'no') and reply:
                dec['reply_to_prompt'] = round(nxt_prompt[0] - reply['t']) if nxt_prompt else None
            rec['decisions'].append(dec)
        # dealer phase, anchored on Resolved
        if resolved:
            tr = resolved['t']
            hide = next((t for t, k, v in L if k == 'decisions' and t > tr and not v), None)
            put('resolved_to_decisions_hidden', tr, hide)
            dl = [e for e in de if e['t'] > tr]
            if dl:
                put('resolved_to_hole', tr, dl[0]['t'])
                rec['dealer_draws'] = [round(b['t'] - a['t']) for a, b in zip(dl, dl[1:])]
                if rec['dealer_draws']:
                    beats['hole_to_draw1'] = rec['dealer_draws'][0]
                    if len(rec['dealer_draws']) > 1:
                        rec['draw_to_draw'] = rec['dealer_draws'][1:]
            last_dealer = dl[-1]['t'] if dl else None
            busts = [e for e in res if e['new'].lower() == 'bust']
            if busts:
                rec['bust_marker_ms'] = round(busts[0]['t'] - t0)
            # the result is the first player marker text shown after the dealer's last card (a bust is shown at once)
            after = [e for e in res if last_dealer is None or e['t'] > last_dealer]
            r0 = after[0] if after else None
            rec['result_texts'] = sorted({e['new'] for e in res})
            if r0:
                put('resolved_to_result', tr, r0['t'])
                put('last_dealer_card_to_result', last_dealer, r0['t'])
            anchor = r0['t'] if r0 else last_dealer
            if anchor:
                bals = [(t, v) for t, k, v in L if k == 'balance' and t >= anchor - 200]
                before = next((v for t, k, v in reversed(log) if k == 'balance' and t < anchor - 200), None)
                num = lambda x: float(re.sub(r'[^0-9.]', '', x)) if x else None
                up = next((t for t, v in bals if before and num(v) > num(before)), None)
                if up:
                    put('result_to_balance_credit', anchor, up)
                put('result_to_markers_cleared' if r0 else 'bust_last_dealer_card_to_markers_cleared', anchor, cleared)
            bo = next((a for s, a, b in intervals if s.upper().startswith('PLACE YOUR BETS') and a > tr), None)
            rebet = next((t for t, k, v in L if k == 'deal' and v in ('REBET', 'DEAL') and t > tr), None)
            rec['betting_open_source'] = 'status PLACE YOUR BETS'
            if bo is None and rebet is not None:  # phones show no PLACE YOUR BETS status: the REBET button marks betting open
                bo = rebet; rec['betting_open_source'] = 'REBET button'
            put('markers_cleared_to_betting_open', cleared, bo)
            put('resolved_to_betting_open', tr, bo)
            put('resolved_to_rebet_label', tr, rebet)
            put('deal_press_to_betting_open', t0, bo)
            # visible win-message roles
            wm = [(t, v) for t, k, v in L if k == 'roles' and t > tr and 'winning-message' in v]
            if wm:
                put('resolved_to_win_message', tr, wm[0][0])
                end = next((t for t, k, v in L if k == 'roles' and t > wm[-1][0] and 'winning-message' not in v), None)
                put('win_message_shown', wm[0][0], end)
        rec['beats'] = beats
        # event list for the audio matcher: (ms from the deal press, kind)
        ev = [(0, 'deal_press')]
        ev += [(round(e['t'] - t0), 'land_player') for e in pe] + [(round(e['t'] - t0), 'land_dealer') for e in de]
        ev += [(round(c['t'] - t0), 'press_' + c['label'][5:]) for c in clicks]
        ev += [(round(p[0] - t0), 'prompt') for p in prompts]
        if resolved:
            ev.append((round(resolved['t'] - t0), 'resolved'))
        ev += [(round(e['t'] - t0), 'result_' + e['new'].lower()) for e in res]
        if cleared:
            ev.append((round(cleared - t0), 'markers_cleared'))
        ev += [(a_ms, 'status_on:' + s_) for s_, a_ms, b_ms in rec['status']]
        rec['events'] = sorted(ev)
        rec['n_player_lands'] = len(pe); rec['n_dealer_lands'] = len(de)
        out.append(rec)
    return out


if __name__ == '__main__':
    for d in sys.argv[1:]:
        for r in analyse(d):
            print(json.dumps(r))
