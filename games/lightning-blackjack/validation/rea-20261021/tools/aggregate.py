# python3 aggregate.py OUT_DIR DEVICE:ROUNDS_JSONL[:CAMERA_JSONL[:AUDIO_JSONL]] ...
# Distributions and the frozen cadence bands of First Person Lightning Blackjack from this campaign's
# per-round records (analyse.py) and camera moves (camera.py). Writes OUT_DIR/distributions.json and
# OUT_DIR/cadence-bands.json. The bands become EDGE test fixtures: a beat passes when it falls inside
# [min - tolerance, max + tolerance] of its row.
import json, sys, statistics, collections, os

out = sys.argv[1]
SPECS = [a.split(':') for a in sys.argv[2:]]


def dist(xs):
    xs = sorted(x for x in xs if x is not None)
    if not xs:
        return None
    q = lambda p: xs[min(len(xs) - 1, int(round(p * (len(xs) - 1))))]
    return {'n': len(xs), 'min': xs[0], 'p10': q(.1), 'median': q(.5), 'p90': q(.9), 'max': xs[-1],
            'mean': round(statistics.mean(xs), 1), 'sd': round(statistics.pstdev(xs), 1) if len(xs) > 1 else 0.0}


def outcome(r):
    st = [h[1] for h in r.get('final_hands') or []]
    if not st:
        return 'unresolved'
    if any(s in ('Win', 'Blackjack') for s in st):
        return 'win'
    if any(s == 'Push' for s in st):
        return 'push'
    if all(s == 'Bust' for s in st):
        return 'bust'
    return 'lose'


def split_round(r):
    return any(d['d'] == 'split' for d in r.get('decisions', []))


# --- beat catalogue: name -> (anchor description, kind, configured value from the bundle, note)
CAT = {
    'deal_press_to_game': ('DEAL pressed (client log)', 'network', None, 'server round trip; not a presentation beat'),
    'game_to_p1': ('Game message', 'dom', 'nudge 50 ms + flight distance/2.5 s', "player's first card lands (total shown)"),
    'deal_press_to_p1': ('DEAL pressed', 'dom', None, "player's first card lands"),
    'p1_to_d1': ('player card 1 landed', 'dom', 'nudge 50 ms + flight 1.2 x distance/2.5 s', "dealer's up card lands"),
    'd1_to_p2': ('dealer card 1 landed', 'dom', 'nudge 50 ms + flight distance/2.5 s', "player's second card lands"),
    'p2_to_first_prompt': ('player card 2 landed', 'dom', 'hole card flight + seat camera 1000 ms (Vr)', 'decision or insurance prompt enabled'),
    'game_to_first_prompt': ('Game message', 'dom', None, 'first prompt enabled'),
    'resolved_to_decisions_hidden': ('Resolved message', 'dom', 'ot(1000) after any final card', 'decision buttons hidden'),
    'resolved_to_hole': ('Resolved message', 'dom', '1000 ms + dealer camera 1000 ms (Vr) + reveal 350 ms', "dealer's hole card revealed (total shown)"),
    'hole_to_draw1': ('hole card revealed', 'dom', 'ot(500) + nudge 50 ms + flight 1.2 x distance/2.5 s', "dealer's first drawn card lands"),
    'draw_to_draw': ('previous dealer card landed', 'dom', 'nudge 50 ms + flight 1.2 x distance/2.5 s', 'next dealer card lands'),
    'last_dealer_card_to_result': ('last dealer card landed', 'dom', 'payout camera 1250 ms (Fr) then hand markers', 'hand result shown (Win/Lose/Push/BJ)'),
    'resolved_to_result': ('Resolved message', 'dom', None, 'hand result shown'),
    'result_to_balance_credit': ('hand result shown', 'dom', None, 'balance credited (wins and pushes)'),
    'result_to_markers_cleared': ('hand result shown', 'dom', 'chip payouts + 700 ms (wins) + 1000 ms, then collect', 'hand markers removed (cards collected)'),
    'bust_last_dealer_card_to_markers_cleared': ('last dealer card landed (player bust)', 'dom', None, 'hand markers removed'),
    'markers_cleared_to_betting_open': ('hand markers removed', 'dom', 'collect 350-850 + 600 + 500 ms, lightning strike 1500 ms (wins), betting camera 1250 ms (Fr)', 'PLACE YOUR BETS shown, REBET available'),
    'resolved_to_betting_open': ('Resolved message', 'dom', None, 'PLACE YOUR BETS shown'),
    'deal_press_to_betting_open': ('DEAL pressed', 'dom', None, 'whole round, including the player\'s own decision time'),
    'resolved_to_win_message': ('Resolved message', 'dom', None, 'win message (amount) visible'),
    'win_message_shown': ('win message visible', 'dom', None, 'win message duration'),
}
DEC = {
    'hit_click_to_reply': ('HIT pressed (client log)', 'network', None, 'server reply'),
    'hit_reply_to_land': ('DecisionMaking message', 'dom', 'nudge 50 ms + flight distance/2.5 s', 'hit card lands'),
    'hit_land_to_prompt': ('hit card landed', 'dom', None, 'next decision prompt enabled'),
    'double_reply_to_land': ('DecisionMaking/Resolved message', 'dom', 'nudge 50 ms + flight (double-down card, turned)', 'double card lands'),
    'split_reply_to_prompt': ('DecisionMaking message', 'dom', 'lift 50 ms + place 140 ms + two deals', 'first split hand prompt enabled'),
    'insurance_reply_to_prompt': ('insurance answer reply', 'dom', 'DEALER DOES (NOT) HAVE BLACKJACK 2000 ms', 'decision prompt enabled'),
}
TOL = {'dom': 100, 'network': 300, 'video': 150, 'audio': 150}

def profile(R, C, AU):
    rows = []; dists = {}
    groups = collections.defaultdict(list)
    for r in R:
        o = outcome(r); sp = split_round(r)
        for k, v in r['beats'].items():
            if k == 'result_to_balance_credit' and o in ('lose', 'bust'):
                continue  # a later debit/credit (next round's rebet), not this round's payout
            branch = 'all'
            if k in ('result_to_markers_cleared', 'markers_cleared_to_betting_open', 'resolved_to_betting_open', 'last_dealer_card_to_result', 'result_to_balance_credit', 'resolved_to_result', 'resolved_to_win_message', 'win_message_shown', 'deal_press_to_betting_open'):
                branch = o
            if sp and k not in ('deal_press_to_game', 'game_to_p1', 'p1_to_d1', 'd1_to_p2', 'deal_press_to_p1', 'p2_to_first_prompt', 'game_to_first_prompt'):
                branch = 'split-' + branch
            groups[(k, branch)].append(v)
        for x in r.get('draw_to_draw') or []:
            groups[('draw_to_draw', 'all')].append(x)
        for d in r.get('decisions', []):
            if d.get('in_split_round') and d['d'] != 'split':
                continue
            n = {'yes': 'insurance', 'no': 'insurance'}.get(d['d'], d['d'])
            for f in ('click_to_reply', 'reply_to_land', 'land_to_prompt', 'reply_to_prompt'):
                if d.get(f) is not None:
                    br = 'last' if d.get('reply') == 'Resolved' else 'more'
                    groups[(f'{n}_{f}', br if f == 'reply_to_land' else 'all')].append(d[f])
    for (k, b), xs in sorted(groups.items()):
        meta = CAT.get(k) or DEC.get(k) or ('see analyse.py', 'dom', None, '')
        D = dist(xs)
        dists[f'{k}|{b}'] = D
        tol = TOL[meta[1]]
        rows.append({'beat': k, 'branch': b, 'anchor': meta[0], 'kind': meta[1], 'meaning': meta[3], 'configured': meta[2],
                     'observed': D, 'tolerance_ms': tol, 'band_ms': [max(0, D['min'] - tol), D['max'] + tol] if D else None})
    # camera moves (video): classify by order inside the round
    cam = collections.defaultdict(list)
    for c in C:
        mf = c.get('moves_from_deal') or []; res = c.get('resolved_ms')
        pre = [m for m in mf if res is None or m[0] < res - 300]
        post = c.get('moves_from_resolved') or []
        if pre:
            cam[('camera_to_seat_view', 'start_from_deal')].append(pre[-1][0]); cam[('camera_to_seat_view', 'duration')].append(pre[-1][1] - pre[-1][0])
        names = ['camera_to_dealer_view', 'camera_to_payout_view', 'camera_to_betting_view']
        if len(post) >= 3:
            for nm, m in zip(names, post[-3:]):
                cam[(nm, 'start_from_resolved')].append(m[0]); cam[(nm, 'duration')].append(m[1] - m[0])
    CONF = {'camera_to_seat_view': 'Vr 1000 ms, SineEase ease-out; betting -> seat/decision pose',
            'camera_to_dealer_view': 'Vr 1000 ms, SineEase ease-out; seat -> dealer pose',
            'camera_to_payout_view': 'Fr 1250 ms, SineEase ease-out; dealer -> payout pose (same as seat pose)',
            'camera_to_betting_view': 'Fr 1250 ms, SineEase ease-out; payout -> betting pose'}
    for (k, b), xs in sorted(cam.items()):
        D = dist(xs); dists[f'{k}|{b}'] = D
        rows.append({'beat': k, 'branch': b, 'anchor': 'CLIENT_PRESSED_DEAL' if 'deal' in b else ('Resolved message' if 'resolved' in b else 'move start'),
                     'kind': 'video', 'meaning': 'motion-energy run over static scenery (threshold crossing; easing tails below threshold are not counted)',
                     'configured': CONF[k], 'observed': D, 'tolerance_ms': TOL['video'], 'band_ms': [max(0, D['min'] - TOL['video']), D['max'] + TOL['video']] if D else None})
    fq = [r['frame_ms'] for r in R if r.get('frame_ms')]
    sessions = sorted({r['session'] for r in R})
    oc = collections.Counter(outcome(r) for r in R)

    # audio cues: onset offsets around visual events (recorded audio; +30-40 ms capture-chain latency included)
    AUDIO_NAMES = {'land_player': 'cardFlip on a player card landing', 'land_dealer': 'cardFlip on a dealer card landing',
                   'press_hit': 'hit cue on the HIT press', 'press_stand': 'stand cue on the STAND press', 'press_split': 'split cue on the SPLIT press',
                   'press_double': 'double cue on the DOUBLE press', 'result_win': 'win cue with the Win marker', 'result_lose': 'losing-chips cue with the Lose marker',
                   'result_bust': 'cue with the Bust marker', 'markers_cleared': 'collect-cards cue', 'deal_press': 'UI click on DEAL'}
    ag = collections.defaultdict(list)
    for a in AU:
        for n in a.get('near', []):
            if n['event'] in AUDIO_NAMES and n['onset_offset'] is not None:
                ag[n['event']].append(n['onset_offset'])
    for k, xs in sorted(ag.items()):
        D = dist(xs); dists[f'audio_{k}|all'] = D
        rows.append({'beat': f'audio_{k}', 'branch': 'all', 'anchor': k, 'kind': 'audio', 'meaning': AUDIO_NAMES[k],
                     'configured': 'cue fired by code on this event (bundle-constants.json sounds.triggers_from_code)', 'observed': D,
                     'tolerance_ms': TOL['audio'], 'band_ms': [D['min'] - TOL['audio'], D['max'] + TOL['audio']]})
    fq = [r['frame_ms'] for r in R if r.get('frame_ms')]
    oc = collections.Counter(outcome(r) for r in R)
    return {'rounds': len(R), 'outcomes': dict(oc), 'sessions': sorted({r['session'] for r in R}),
            'game_frame_interval_ms': {'p50_median_over_sessions': statistics.median([f['p50'] for f in fq]) if fq else None,
                                       'p90_median_over_sessions': statistics.median([f['p90'] for f in fq]) if fq else None},
            'beats': rows}, dists


profiles = {}; all_d = {}
for spec in SPECS:
    dev, rf = spec[0], spec[1]
    cf = spec[2] if len(spec) > 2 and spec[2] else None
    af = spec[3] if len(spec) > 3 and spec[3] else None
    R = [r for r in (json.loads(l) for l in open(rf) if l.strip()) if 'error' not in r]
    C = [json.loads(l) for l in open(cf) if l.strip()] if cf else []
    AU = [json.loads(l) for l in open(af) if l.strip()] if af else []
    profiles[dev], d = profile(R, C, AU)
    all_d[dev] = d
cad = {
    'schema_version': 1,
    'campaign': 'games-local REA Lightning Blackjack 2026-10-21',
    'reference': 'https://games.evolution.com/first-person/first-person-lightning-blackjack/',
    'playback_rates': {'offered': ['normal'],
                       'note': 'The table offers one rate. The client supports fast and normal (speed modes [fast, normal]) only when the served config sets speed_mode; this table does not, so the settings show no Game speed control, help has no Speed Mode chapter, and the client runs at its default, Normal. Fast values from the bundle are in bundle-constants.json, not measured.'},
    'clock': "ms. Anchors: CLIENT_PRESSED_DEAL / CLIENT_PRESSED_BJ_DECISION (the client logs these to its socket at the moment of the press), the arrival of the server messages Game / DecisionMaking / Resolved, and DOM changes stamped on the game frame's own requestAnimationFrame (page epoch clock). Video: compositor frame timestamps. Audio: wall-clock packet stamps of the private null-sink capture.",
    'capture_quality_note': 'The shared workstation ran at load 70-90 on 20 cores during the campaign, so the game rendered at about 15-20 fps instead of 60 (see game_frame_interval_ms per profile). DOM beats are quantised to that frame interval, which is why the DOM tolerance is 100 ms (CM-36 used 50 ms at 60 fps). Card and camera animations are time-based, so their durations survive a low frame rate; video camera-move durations are threshold crossings and read shorter than the configured eased moves.',
    'tolerance_ms': TOL,
    'check': 'a timing test passes when an EDGE beat falls inside band_ms = [min - tolerance, max + tolerance] of its row; branches split rows by outcome (win/lose/push/bust) and by split rounds',
    'profiles': {'normal': profiles},
}
os.makedirs(out, exist_ok=True)
json.dump(cad, open(os.path.join(out, 'cadence-bands.json'), 'w'), indent=1)
json.dump({'normal': all_d}, open(os.path.join(out, 'distributions.json'), 'w'), indent=1)
print({k: (v['rounds'], v['outcomes'], len(v['beats'])) for k, v in profiles.items()})
