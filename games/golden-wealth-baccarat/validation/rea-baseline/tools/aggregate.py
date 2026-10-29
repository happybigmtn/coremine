"""aggregate.py RAW OUTDIR -- join DOM/websocket beats (analyse.py), pixel beats (video.py) and sound segments
(segs.py) per round, classify each round's branch, and write:
  aggregate.py RAW OUTDIR               from the private captures
  aggregate.py --rounds ROUNDS OUTDIR   re-freeze from committed round records (rounds.jsonl)
  OUTDIR/rounds.jsonl        one record per timed round (no session tokens, no ids)
  OUTDIR/distributions.json  n/min/p10/median/p90/max/mean/sd for every beat, per device and branch
  OUTDIR/cadence-bands.json  the frozen timing bands (the test fixture), see 'check' inside
Sessions are discovered from RAW/*/session.json; rounds with an error are dropped. Runs the three per-session
scripts itself (analyse.py, video.py and, for music-muted sessions, segs.py)."""
import json, os, subprocess, sys, statistics as S

HERE_ = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE_)  # faces.py, also under python -I
import faces as F  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
PY = os.environ.get('PYTHON', sys.executable)
DEVICE_SESSIONS = {  # session-name prefix -> device key in the bands
    'desktop-': 'desktop', 'small-': 'small', 'portrait-normal': 'phone_portrait', 'portrait-nomusic': 'phone_portrait',
    'landscape-': 'phone_landscape', 'portrait-dpr3-': 'phone_portrait',
}
DEVICE_LABEL = {
    'desktop': 'desktop 1440x900 (headless GPU Chromium; game frame 1440x810 canvas)',
    'small': 'desktop 1024x768 (headless GPU Chromium; letterboxed 16:9 canvas)',
    'phone_portrait': 'phone portrait 390x844 (Android Chrome UA, touch, page DPR 3; game frame DPR 1)',
    'phone_landscape': 'phone landscape 844x390 (Android Chrome UA, touch, page DPR 3; game frame DPR 1)',
}
SIG_DEV = {'desktop': 'desktop', 'small': 'small', 'phone_portrait': 'portrait', 'phone_landscape': 'landscape'}
TOL = {'dom': 50, 'ws': 50, 'video': 100, 'audio': 150}

def run(args):
    return subprocess.run([PY] + args, capture_output=True, text=True, check=True, cwd=HERE).stdout

def device_of(name):
    for p, d in DEVICE_SESSIONS.items():
        if name.startswith(p): return d
    return None

def stats(v):
    v = sorted(v); n = len(v)
    if not n: return None
    q = lambda p: v[min(n - 1, max(0, int(round(p * (n - 1)))))]
    return {'n': n, 'min': round(v[0], 1), 'p10': round(q(.1), 1), 'median': round(S.median(v), 1), 'p90': round(q(.9), 1),
            'max': round(v[-1], 1), 'mean': round(S.mean(v), 1), 'sd': round(S.pstdev(v), 1) if n > 1 else 0.0}

def classify_audio(segs, r, v):
    b = r['beats']; res = b.get('result'); cr = b.get('credit'); bo = b.get('bets_open'); ret = v.get('cam_to_table_start')
    out = {'unclassified': []}; slides = []; flips = []; settles = []
    gold_end = None
    for s0, s1, pk, cen in segs:
        d = s1 - s0
        if 'deal_tap' not in out and -150 <= s0 <= 400: out['deal_tap'] = [s0, d]; continue
        if 'hud_cue' not in out and 600 <= s0 <= 1700 and 1250 <= cen <= 1750 and 450 <= d <= 900: out['hud_cue'] = [s0, d]; continue
        if 'golden_reveal' not in out and 1500 <= s0 <= 3200 and d >= 1500: out['golden_reveal'] = [s0, d]; gold_end = s1; continue
        if gold_end and s0 > gold_end and (res is None or s0 < res) and 80 <= d <= 170 and pk > -33.5 and cen > 3000: slides.append(s0); continue
        if gold_end and s0 > gold_end and (res is None or s0 < res) and 50 <= d <= 140 and -42 < pk <= -33.5 and cen > 2800: flips.append(s0); continue
        if gold_end and s0 > gold_end and (res is None or s0 < res + 300) and d <= 70 and pk <= -44: settles.append(s0); continue
        if res is not None and 'result_sound' not in out and -2600 <= s0 - res <= 900 and pk > -22 and d >= 600:
            out['result_sound'] = [s0, d]; continue
        if cr is not None and 'credit_cue' not in out and abs(s0 - cr) <= 400 and pk < -28: out['credit_cue'] = [s0, d]; continue
        if ret is not None and 'cam_return_whoosh' not in out and abs(s0 - ret) <= 300 and cen > 3300: out['cam_return_whoosh'] = [s0, d]; continue
        if bo is not None and 'bets_open_cue' not in out and -200 <= s0 - bo <= 500 and 1250 <= cen <= 1750: out['bets_open_cue'] = [s0, d]; continue
        out['unclassified'].append([s0, d, pk, cen])
    out['card_slides'] = slides; out['card_flips'] = flips; out['card_settles'] = settles
    return out

def collect(raw, outdir):
    """Run the per-session scripts over RAW and join their output into round records."""
    sessions = sorted(d for d in os.listdir(raw) if os.path.exists(os.path.join(raw, d, 'session.json')) and device_of(d))
    tmp = os.path.join(outdir, '.tmp'); os.makedirs(tmp, exist_ok=True)
    rows = []
    for name in sessions:
        dev = device_of(name)
        dom = run(['analyse.py', raw, name]); open(os.path.join(tmp, name + '.jsonl'), 'w').write(dom)
        R = [json.loads(l) for l in dom.splitlines() if l.strip()]
        V = {}
        if os.path.exists(os.path.join(raw, name, 'signals.json')):
            V = {v['round']: v for v in (json.loads(l) for l in run(['video.py', raw, os.path.join(tmp, name + '.jsonl')]).splitlines())}
        A = {}
        if R and R[0]['music_muted'] and os.path.exists(os.path.join(raw, name, 'audio.mka')):
            A = {a['round']: a['segments'] for a in (json.loads(l) for l in run(['segs.py', raw, os.path.join(tmp, name + '.jsonl')]).splitlines())}
        for r in R:
            v = V.get(r['round'], {}); w = r['winner']
            boosted = bool((w == 'Player' and r['player_matches']) or (w == 'Banker' and r['banker_matches']))
            losing_match = bool((w == 'Player' and r['banker_matches']) or (w == 'Banker' and r['player_matches']))
            outcome = 'tie' if w == 'Tie' else ('boosted_win' if boosted else ('losing_match' if losing_match else 'plain_win'))
            rec = {k: r[k] for k in ('session', 'round', 'commit_epoch', 'device', 'music_muted', 'winner', 'natural', 'player_cards', 'banker_cards',
                                     'player_score', 'banker_score', 'player_pair', 'banker_pair', 'golden', 'player_matches',
                                     'banker_matches', 'cards_dealt', 'payouts', 'balance_before', 'balance_after', 'banner_text')}
            rec['device_key'] = dev; rec['outcome'] = outcome
            rec['dom'] = r['beats']; rec['video'] = {k: x for k, x in v.items() if k not in ('session', 'round')}
            if r['round'] in A:
                rec['audio_segments'] = A[r['round']]; rec['audio'] = classify_audio(A[r['round']], r, v)
            rows.append(rec)
    for f in os.listdir(tmp): os.remove(os.path.join(tmp, f))
    os.rmdir(tmp)
    return rows

def face_detections(rs):
    """How many of a device's rounds reconcile their face detections, and every one that does not, with why."""
    un = []
    for x in rs:
        r = F.of_round(x)
        if not r['resolved']:
            un.append({'session': x['session'], 'round': x['round'], 'cards_dealt': x['cards_dealt'],
                       'detections': len((x.get('video') or {}).get('faces') or []), 'reason': r['reason']})
    return {'resolved': len(rs) - len(un), 'unresolved': un,
            'rule': 'a round freezes its faces only with one detection per dealt card, strictly increasing, the last before the result (tools/faces.py); unresolved rounds stay in rounds.jsonl as evidence'}

def freeze(rows):
    """The distributions and the frozen bands of a set of round records -> (distributions, cadence)."""
    # beat extractors: (cue, beat, anchor, kind, fn(rec) -> value or None, configured)
    def dom(k): return lambda x: x['dom'].get(k)
    def vid(k): return lambda x: x['video'].get(k)
    def rel(f, g): return lambda x: (f(x) - g(x)) if f(x) is not None and g(x) is not None else None
    def aud(k, i=0): return lambda x: (x.get('audio') or {}).get(k, [None])[i] if (x.get('audio') or {}).get(k) else None
    # face rows freeze reconciled rounds only (faces.py): one detection per dealt card, in order, before the result
    def face(n):
        def at(x):
            f = F.resolved_faces(x) or []; return f[n] if len(f) > n else None
        return at
    def faces_last(x):
        f = F.resolved_faces(x); return f[-1] if f else None
    def interval(x):
        g = [x['video'].get(f'golden_in_{k}') for k in range(1, 6)]
        if any(t is None for t in g): return None
        return (g[-1] - g[0]) / 4
    def flips(x, n):
        a = (x.get('audio') or {}).get('card_flips') or []; return a[n] if len(a) > n else None
    def slides(x, n):
        a = (x.get('audio') or {}).get('card_slides') or []; return a[n] if len(a) > n else None
    res = dom('result')
    BEATS = [
        ('Commit', 'input_to_commit', 'deal_input', 'ws', dom('input_to_commit'), None),
        ('Commit', 'server_result', 'commit', 'ws', dom('server_result'), None),
        ('Bets close', 'hud_out_start', 'commit', 'dom', dom('hud_out_start'), None),
        ('Bets close', 'hud_out_end', 'commit', 'dom', dom('hud_out_end'), None),
        ('Bets close', 'fee_banner_out_start', 'commit', 'dom', dom('fee_banner_out_start'), None),
        ('Bets close', 'fee_banner_out_end', 'commit', 'dom', dom('fee_banner_out_end'), None),
        ('Bets close', 'roads_out_end', 'commit', 'dom', dom('roads_out_end'), None),
        ('Golden round', 'golden_in_1', 'commit', 'video', vid('golden_in_1'), None),
        ('Golden round', 'golden_in_2', 'commit', 'video', vid('golden_in_2'), None),
        ('Golden round', 'golden_in_3', 'commit', 'video', vid('golden_in_3'), None),
        ('Golden round', 'golden_in_4', 'commit', 'video', vid('golden_in_4'), None),
        ('Golden round', 'golden_in_5', 'commit', 'video', vid('golden_in_5'), None),
        ('Golden round', 'golden_interval', 'duration', 'video', interval, None),
        ('Golden round', 'golden_first', 'commit', 'video', vid('golden_first'), None),
        ('Golden round', 'golden_all', 'commit', 'video', vid('golden_all'), None),
        ('Camera to deal view', 'cam_to_deal_start', 'commit', 'video', vid('cam_to_deal_start'), None),
        ('Camera to deal view', 'cam_to_deal_end', 'commit', 'video', vid('cam_to_deal_end'), None),
        ('Camera to deal view', 'cam_to_deal_dur', 'duration', 'video', vid('cam_to_deal_dur'), {'desktop': 2000, 'small': 2000, 'phone_portrait': 1000, 'phone_landscape': 1000}),
        ('Camera to deal view', 'golden_all_to_cam', 'duration', 'video', rel(vid('cam_to_deal_start'), vid('golden_all')), None),
        ('Deal', 'face_1', 'commit', 'video', face(0), None),
        ('Deal', 'face_2', 'commit', 'video', face(1), None),
        ('Deal', 'face_3', 'commit', 'video', face(2), None),
        ('Deal', 'face_4', 'commit', 'video', face(3), None),
        ('Deal', 'face_last_to_result', 'duration', 'video', rel(res, faces_last), None),
        ('Result', 'result', 'commit', 'dom', res, None),
        ('Result', 'last_win_title', 'result', 'dom', rel(dom('last_win_title'), res), None),
        ('Result', 'result_banner_dur', 'duration', 'dom', dom('result_banner_dur'), None),
        ('Credit', 'credit', 'result', 'dom', rel(dom('credit'), res), None),
        ('Credit', 'golden_out', 'result', 'video', rel(vid('golden_out'), res), None),
        ('Credit', 'felt_clear', 'result', 'video', rel(vid('felt_clear'), res), None),
        ('Camera to table', 'cam_to_table_start', 'result', 'video', rel(vid('cam_to_table_start'), res), None),
        ('Camera to table', 'cam_to_table_after_credit', 'duration', 'video', rel(vid('cam_to_table_start'), dom('credit')), None),
        ('Camera to table', 'cam_to_table_dur', 'duration', 'video', vid('cam_to_table_dur'), 1500),
        ('Bets open', 'rebet_label', 'result', 'dom', rel(dom('rebet_label'), res), None),
        ('Bets open', 'bets_open', 'result', 'ws', rel(dom('bets_open'), res), None),
        ('Bets open', 'bets_open_after_credit', 'duration', 'ws', rel(dom('bets_open'), dom('credit')), None),
        ('Bets open', 'hud_in_start', 'bets_open', 'dom', rel(dom('hud_in_start'), dom('bets_open')), None),
        ('Bets open', 'hud_in_dur', 'duration', 'dom', dom('hud_in_dur'), None),
        ('Bets open', 'fee_banner_in', 'bets_open', 'dom', rel(dom('fee_banner_in'), dom('bets_open')), None),
        ('Bets open', 'cycle', 'commit', 'ws', dom('bets_open'), None),
        ('Sound', 'deal_tap_sound', 'commit', 'audio', aud('deal_tap'), None),
        ('Sound', 'hud_cue_sound', 'commit', 'audio', aud('hud_cue'), None),
        ('Sound', 'golden_reveal_sound_start', 'commit', 'audio', aud('golden_reveal'), None),
        ('Sound', 'golden_reveal_sound_dur', 'duration', 'audio', aud('golden_reveal', 1), None),
        ('Sound', 'golden_sound_to_first_card', 'duration', 'audio', rel(vid('golden_in_1'), aud('golden_reveal')), None),
        ('Sound', 'card_slide_1_sound', 'commit', 'audio', lambda x: slides(x, 0), None),
        ('Sound', 'card_slide_interval', 'duration', 'audio', lambda x: (slides(x, 3) - slides(x, 0)) / 3 if slides(x, 3) is not None else None, None),
        ('Sound', 'card_flip_1_sound', 'commit', 'audio', lambda x: flips(x, 0), None),
        ('Sound', 'flip_sound_to_face', 'duration', 'audio', rel(face(0), lambda x: flips(x, 0)), None),
        ('Sound', 'result_sound', 'result', 'audio', rel(aud('result_sound'), res), None),
        ('Sound', 'result_sound_dur', 'duration', 'audio', aud('result_sound', 1), None),
        ('Sound', 'credit_sound', 'credit', 'audio', rel(aud('credit_cue'), dom('credit')), None),
        ('Sound', 'cam_return_sound', 'cam_to_table_start', 'audio', rel(aud('cam_return_whoosh'), vid('cam_to_table_start')), None),
        ('Sound', 'bets_open_sound', 'bets_open', 'audio', rel(aud('bets_open_cue'), dom('bets_open')), None),
    ]
    BRANCH = {
        'all': lambda x: True,
        'plain_win': lambda x: x['outcome'] == 'plain_win', 'losing_match': lambda x: x['outcome'] == 'losing_match', 'boosted_win': lambda x: x['outcome'] == 'boosted_win', 'tie': lambda x: x['outcome'] == 'tie',
        'cards_4': lambda x: x['cards_dealt'] == 4, 'cards_5': lambda x: x['cards_dealt'] == 5, 'cards_6': lambda x: x['cards_dealt'] == 6,
    }
    # beats whose spread is explained by a branch are frozen per branch, the rest over all rounds
    SPLIT = {'result': 'cards', 'face_last_to_result': 'outcome', 'face_3': 'cards', 'face_4': 'cards', 'credit': 'outcome', 'golden_out': 'outcome',
             'felt_clear': 'outcome', 'cam_to_table_start': 'outcome', 'rebet_label': 'outcome', 'bets_open': 'outcome', 'cycle': 'outcome',
             'result_banner_dur': 'outcome', 'result_sound': 'outcome', 'result_sound_dur': 'outcome'}
    # duration rows that are a lead between two independent sources, whose sign the reference does not fix: a negative
    # minimum is allowed and labelled (check_cadence.py rejects any other negative duration row)
    SIGNED = {
        'cam_to_table_after_credit': 'cross-source lead: compositor camera motion less the DOM balance change; the reference starts its return flight on its own timer, so the order is observed (positive on desktop), not fixed',
        'flip_sound_to_face': 'cross-source lead: compositor face less the captured flip sound',
        'golden_sound_to_first_card': 'cross-source lead: compositor first Golden card less the captured reveal sound',
    }
    dist = {}; bands = {}
    for dev in DEVICE_LABEL:
        rs = [x for x in rows if x['device_key'] == dev]
        if not rs: continue
        dist[dev] = {}
        out_beats = []
        for cue, beat, anchor, kind, fn, conf in BEATS:
            if dev == 'phone_landscape' and kind == 'video' and not beat.startswith('cam_'): continue
            dist[dev][beat] = {}
            cfg = (conf[dev] if isinstance(conf, dict) else conf) if conf is not None else None
            for bn, bp in BRANCH.items():
                vals = [fn(x) for x in rs if bp(x)]; vals = [v for v in vals if v is not None]
                # a camera move measured at under half its configured duration is a detection failure (the motion
                # region saw only part of the move at a 40-60 ms frame interval): counted, not frozen
                rej = [v for v in vals if cfg and v < 0.5 * cfg]; vals = [v for v in vals if not (cfg and v < 0.5 * cfg)]
                st = stats(vals)
                if st:
                    if rej: st['rejected_detection_failures'] = len(rej)
                    dist[dev][beat][bn] = st
            split = SPLIT.get(beat)
            branches = ['all'] if not split else (['cards_4', 'cards_5', 'cards_6'] if split == 'cards' else ['plain_win', 'losing_match', 'boosted_win', 'tie'])
            for bn in branches:
                st = dist[dev][beat].get(bn)
                if not st: continue
                row = {'cue': cue, 'beat': beat, 'branch': bn, 'anchor': anchor, 'kind': kind,
                       'observed': {k: st[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL[kind]}
                if st.get('rejected_detection_failures'): row['rejected_detection_failures'] = st['rejected_detection_failures']
                if beat in SIGNED: row['signed'] = SIGNED[beat]
                if conf is not None: row['configured'] = conf[dev] if isinstance(conf, dict) else conf
                if conf is not None: row['configured_source'] = 'bundle camera targets: desktop TableFocus->TableDealing deal.duration ?? 2 s, mobile animateFrom TableFocus duration ?? 1 s; TableDealing->TableFocus 1.5 s; SineEase in-out'
                if kind == 'audio': row['source'] = 'music-muted sessions only'
                out_beats.append(row)
        bands[dev] = {'device': DEVICE_LABEL[dev], 'rounds': len(rs), 'sessions': sorted({x['session'] for x in rs}),
                      'outcomes': {o: sum(1 for x in rs if x['outcome'] == o) for o in ('plain_win', 'losing_match', 'boosted_win', 'tie')},
                      'cards_dealt': {str(n): sum(1 for x in rs if x['cards_dealt'] == n) for n in (4, 5, 6)},
                      'face_detections': face_detections(rs),
                      'beats': out_beats}
    cad = {
        'schema_version': 1, 'campaign': 'games-local golden-wealth-baccarat REA baseline (2026-10-21)',
        'reference': 'First Person Golden Wealth Baccarat, table rnggwbaccarat001, bundle rngbaccara.goldenweal.59896b8f.js',
        'playback_rates': {'offered': ['normal'], 'note': 'the reference offers no Playback Rate control: no speed control in the HUD, Settings has Sound and Scorecards tabs only, and the served table config carries no game_speed_mode key, so the bundle\'s gameSpeedModeSettings stay undefined; every band below is the single (Normal) rate'},
        'clock': 'ms; commit = the client\'s PlayGame frame (sent when the DEAL handler runs, seen by CDP); result = the result banner (data-role game-result-winner) appearing; credit = the balance text changing after the result (it coincides with the banner leaving); bets_open = the client\'s own BetsOpened log event; page epoch clock for DOM and websocket, compositor frame time for video, capture packet wall clock for audio',
        'tolerance_ms': TOL,
        'check': 'a timing test passes when an EDGE beat falls inside [min - tolerance_ms, max + tolerance_ms] of the row for its device and branch',
        'branches': {'cards_4|5|6': 'cards dealt in the hand (natural or no draw = 4)', 'plain_win': 'Player or Banker wins and neither hand holds a Golden card', 'losing_match': 'Player or Banker wins, the winning hand holds no Golden card and the losing hand holds at least one (its match still plays, then shows as lost)',
                     'boosted_win': 'the winning hand holds at least one Golden card (multiplied payout and the count-up)', 'tie': 'Tie (Player and Banker stakes push)'},
        'devices': bands,
    }
    return dist, cad

def write(rows, outdir):
    """Write rounds.jsonl, distributions.json and cadence-bands.json for `rows` into OUTDIR."""
    os.makedirs(outdir, exist_ok=True)
    dist, cad = freeze(rows)
    for rec in rows:
        if rec.get('video'):
            r = F.of_round(rec)
            rec['video']['face_reconcile'] = {'resolved': True} if r['resolved'] else {'resolved': False, 'reason': r['reason']}
    with open(os.path.join(outdir, 'rounds.jsonl'), 'w') as f:
        for rec in rows: f.write(json.dumps(rec) + '\n')
    json.dump(dist, open(os.path.join(outdir, 'distributions.json'), 'w'), indent=1)
    json.dump(cad, open(os.path.join(outdir, 'cadence-bands.json'), 'w'), indent=1)
    print('rounds', len(rows), {d: b['rounds'] for d, b in cad['devices'].items()})

def main(argv):
    if argv[:1] == ['--rounds']:
        # re-freeze from committed round records (no raw captures needed)
        rows = [json.loads(l) for l in open(argv[1]) if l.strip()]
        write(rows, os.path.abspath(argv[2]))
    else:
        raw, outdir = os.path.abspath(argv[0]), os.path.abspath(argv[1])
        os.makedirs(outdir, exist_ok=True)
        write(collect(raw, outdir), outdir)

if __name__ == '__main__':
    main(sys.argv[1:])
