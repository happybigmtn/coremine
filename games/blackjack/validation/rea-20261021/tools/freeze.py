#!/usr/bin/env python3
"""freeze.py OUT_DIR SESSION_DIR... -> OUT_DIR/cadence-bands.json, distributions.json, rounds.jsonl
Reads each session's rounds.jsonl (analyse.py), camera.json (camera.py) and audio-onsets.json (audio.py).
Rows: every beat's observed distribution per device, its anchor, branch and tolerance."""
import json, sys, os, math, statistics as st
out = sys.argv[1]; sessions = sys.argv[2:]
TOL = {'dom': 100, 'ws': 50, 'video': 150, 'audio': 150, 'dom-badge': 100}
DEV = {'desktop': 'desktop 1440x900 (headless GPU Chromium)', 'small': 'desktop 1024x768', 'portrait': 'phone portrait 390x844 DPR 3, touch', 'landscape': 'phone landscape 844x390 DPR 3, touch'}
def dist(v):
    v = sorted(x for x in v if x is not None)
    if not v: return None
    q = lambda p: v[min(len(v) - 1, max(0, int(round(p * (len(v) - 1)))))]
    return {'n': len(v), 'min': round(v[0], 1), 'p10': round(q(.1), 1), 'median': round(st.median(v), 1), 'p90': round(q(.9), 1), 'max': round(v[-1], 1), 'mean': round(st.mean(v), 1), 'sd': round(st.pstdev(v), 1)}
rows = {}  # (device, cue, beat, anchor, branch, kind) -> values
def add(dev, cue, beat, anchor, kind, val, branch='all'):
    if val is None: return
    rows.setdefault((dev, cue, beat, anchor, branch, kind), []).append(val)
allrounds = []; meta = {}
for sd in sessions:
    name = os.path.basename(sd.rstrip('/'))
    R = [json.loads(l) for l in open(f'{sd}/rounds.jsonl')]
    S = json.load(open(f'{sd}/session.json'))
    cam = json.load(open(f'{sd}/camera.json')) if os.path.exists(f'{sd}/camera.json') else None
    aud = json.load(open(f'{sd}/audio-onsets.json')) if os.path.exists(f'{sd}/audio-onsets.json') else None
    muted = '--mute-music' in S['flags']
    deals = {r['round']: r['deal'] for r in S['rounds'] if r.get('deal')}
    for r in R:
        dev = r['profile']; c = deals[r['round']]; B = r['beats']
        meta.setdefault(dev, {'sessions': set(), 'rounds': 0, 'outcomes': {}})
        meta[dev]['sessions'].add(name); meta[dev]['rounds'] += 1
        oc = '+'.join(r.get('outcomes') or ['none'])
        meta[dev]['outcomes'][oc] = meta[dev]['outcomes'].get(oc, 0) + 1
        allrounds.append({**r, 'deal_epoch_ms': None})
        ins = 'insurance_prompt' in B
        add(dev, 'Commit', 'placebets_sent', 'commit', 'ws', B.get('placebets_sent'))
        add(dev, 'Commit', 'game_received', 'commit', 'ws', B.get('game_received'))
        add(dev, 'Bets closed', 'bets_closed', 'commit', 'dom', B.get('bets_closed'))
        sc = r.get('initial_score_changes') or []
        # card landings: each change of the score set during the initial deal ('0' placeholders ignored)
        land = [t for t, v in sc if '0' not in v]
        for k, t in enumerate(land[:4]):
            add(dev, 'Initial deal', f'card_{k + 1}_landed', 'commit', 'dom', t)
        for k in range(1, min(len(land), 4)):
            add(dev, 'Initial deal', 'card_interval', 'previous card', 'dom', land[k] - land[k - 1])
        add(dev, 'Decision prompt', 'first_prompt', 'commit', 'dom', B.get('first_prompt'), 'with insurance' if ins else 'no insurance')
        add(dev, 'Insurance', 'insurance_prompt', 'commit', 'dom', B.get('insurance_prompt'))
        for e in r.get('decision_beats', []):
            a = e['a']
            if a not in ('hit',): add(dev, 'Decision response', 'prompt_removed', 'decision input', 'dom', e.get('prompt_drop'), a)
            add(dev, 'Decision response', 'prompt_reacts', 'decision input', 'dom', e.get('prompt_change'), a)
            add(dev, 'Decision response', 'message_sent', 'decision input', 'ws', e.get('sent'), a)
            add(dev, 'Decision response', 'server_reply', 'decision input', 'ws', e.get('reply'), a)
            if a in ('hit', 'double', 'split'):
                add(dev, 'Decision response', 'card_landed', 'decision input', 'dom', e.get('score_change'), a)
            if e.get('next_prompt') and e.get('reply_type') == 'DecisionMaking':
                add(dev, 'Decision response', 'next_prompt', 'decision input', 'dom', e.get('next_prompt'), a)
        add(dev, 'Dealer play', 'resolved_after_last_decision', 'last decision input', 'ws', B.get('resolved_after_last_decision'))
        dc = [x for x in (r.get('dealer_score_changes_from_resolved') or []) if x[1] not in ('0',)]
        if len(dc) >= 2:
            add(dev, 'Dealer play', 'hole_card_revealed', 'resolved', 'dom', dc[1][0])
            for k in range(2, len(dc)):
                add(dev, 'Dealer play', 'dealer_draw_interval', 'previous dealer card', 'dom', dc[k][0] - dc[k - 1][0])
            add(dev, 'Dealer play', 'last_dealer_card', 'resolved', 'dom', dc[-1][0])
        res = 'win' if any(o in ('Win', 'Blackjack') for o in (r.get('outcomes') or [])) else ('push' if 'Push' in (r.get('outcomes') or []) else 'loss')
        for k, cue in [('win_message_in', 'Result'), ('balance_credit', 'Credit'), ('win_message_out', 'Result'), ('scores_cleared', 'Collection'), ('rebet_shown', 'Bets open'), ('bets_open', 'Bets open')]:
            if k == 'balance_credit' and res == 'loss': continue
            if k + '@resolved' in B: add(dev, cue, k, 'resolved', 'dom', B[k + '@resolved'], res)
        if len(dc) >= 2 and 'win_message_in' in B:
            add(dev, 'Result', 'win_message_after_last_dealer_card', 'last dealer card', 'dom', B['win_message_in@resolved'] - dc[-1][0], res)
        if 'win_message_in' in B and 'win_message_out' in B:
            add(dev, 'Result', 'win_message_hold', 'duration', 'dom', B['win_message_out'] - B['win_message_in'], res)
        # camera: badge moves (DOM, page clock) when recorded, else video
        bm = r.get('badge_moves') or []
        rs = B.get('resolved_received')
        if bm:
            pre = [m for m in bm if B.get('first_prompt') and m[0] < B['first_prompt'] + 100]
            if pre: add(dev, 'Camera to seat', 'start', 'commit', 'dom-badge', pre[-1][0]); add(dev, 'Camera to seat', 'duration', 'duration', 'dom-badge', pre[-1][1])
            post = [m for m in bm if rs and rs - 200 < m[0] < B.get('bets_open', 1e9) + 300]
            for k, m in enumerate(post[:3]):
                add(dev, f'Camera after resolve #{k + 1}', 'start', 'resolved', 'dom-badge', m[0] - rs, res); add(dev, f'Camera after resolve #{k + 1}', 'duration', 'duration', 'dom-badge', m[1], res)
        if cam:
            mv = [m for m in cam['moves'] if c - 200 < m['start'] < c + 40000]
            pre = [m for m in mv if B.get('first_prompt') and m['start'] - c < B['first_prompt'] + 100]
            if pre: add(dev, 'Camera to seat', 'start', 'commit', 'video', pre[-1]['start'] - c); add(dev, 'Camera to seat', 'duration', 'duration', 'video', pre[-1]['dur'])
            if rs:
                post = [m for m in mv if rs - 200 < m['start'] - c < B.get('bets_open', 1e9) + 300]
                for k, m in enumerate(post[:3]):
                    add(dev, f'Camera after resolve #{k + 1}', 'start', 'resolved', 'video', m['start'] - c - rs, res); add(dev, f'Camera after resolve #{k + 1}', 'duration', 'duration', 'video', m['dur'], res)
        if aud:
            strong = [o['t'] for o in aud['onsets'] if o['flux'] >= (4 if muted else 8)]
            def near(t, lo=-250, hi=250):
                cands = [o - t for o in strong if lo <= o - t <= hi]
                return min(cands, key=abs) if cands else None
            for k, t in enumerate(land[:4]):
                add(dev, 'Audio: card to hand', f'card_{k + 1}_sound_vs_landing', 'card landed (DOM)', 'audio', near(c + t), 'music muted' if muted else 'music on')
            add(dev, 'Audio: deal button', 'first_sound_after_deal', 'commit', 'audio', next((o - c for o in strong if 0 <= o - c <= 1500), None), 'music muted' if muted else 'music on')
            if len(dc) >= 2 and rs:
                add(dev, 'Audio: hole card flip', 'sound_vs_reveal', 'hole revealed (DOM)', 'audio', near(c + rs + dc[1][0], -400, 250), 'music muted' if muted else 'music on')
            if 'win_message_in' in B:
                add(dev, 'Audio: win', 'sound_vs_win_message', 'win message (DOM)', 'audio', near(c + B['win_message_in'], -400, 400), 'music muted' if muted else 'music on')
            for e in r.get('decision_beats', []):
                add(dev, 'Audio: decision click', f'{e["a"]}_sound', 'decision input', 'audio', next((o - (c + e['at']) for o in strong if 0 <= o - (c + e['at']) <= 600), None), 'music muted' if muted else 'music on')
prof = {}
dists = {}
for (dev, cue, beat, anchor, branch, kind), v in sorted(rows.items()):
    d = dist(v)
    P = prof.setdefault(dev, {'device': DEV.get(dev, dev), 'rounds': meta[dev]['rounds'], 'outcomes': meta[dev]['outcomes'], 'sessions': sorted(meta[dev]['sessions']), 'beats': []})
    P['beats'].append({'cue': cue, 'beat': beat, 'branch': branch, 'anchor': anchor, 'kind': kind, 'observed': {k: d[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL[kind]})
    dists[f'{dev}|{cue}|{beat}|{branch}|{kind}'] = d
json.dump(dists, open(f'{out}/distributions.json', 'w'), indent=1)
with open(f'{out}/rounds.jsonl', 'w') as f:
    for r in allrounds: f.write(json.dumps(r) + '\n')
json.dump({'profiles_normal': prof}, open(f'{out}/_profiles.json', 'w'), indent=1)
for dev, P in prof.items():
    print(dev, P['rounds'], len(P['beats']))
