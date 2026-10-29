"""analyse.py DEVICE SESSION_DIR... > rounds.jsonl -- per-round beats, ms from the commit (the DEAL press, or the +1
free-hand press). DOM beats come from the read-only observer (page epoch clock); server beats from the websocket log
(the same epoch clock, received side); card beats from card-features.npy (desktop deal pose, screencast compositor
stamps); audio cues from audio-cues.json (null-sink recording, wall-clock stamped).

Revised 2026-10-22 (Codex reviews of cbe88eec and be31aa13; the campaign ran the version at commit 1d75e14d):
- a face's flip onset is the nearest classified `cards_cardFlip` onset before it, never an onset chosen toward an
  assumed lead; unlabelled and other cues are not flips (the campaign's version pooled every onset and chose the
  one nearest a 230 ms lead, so its flip-lead rows are withdrawn from the bands);
- a stable card state is a contiguous run of that state lasting at least 60 ms, at any sampling rate (the
  campaign's version needed exactly three samples spanning 60 ms, which a smooth 60 fps capture never gives).
Card detections are validated against the hand and the configured order by aggregate.py, not here."""
import json, sys, os
import numpy as np
DEV = None
SLOTN = ['P3', 'P1', 'P2', 'B1', 'B2', 'B3']

def opv(v):
    return None if v is None else float(v.split('@')[0])

def first(log, key, t0, t1, pred):
    for t, k, v in log:
        if k == key and t0 <= t <= t1 and pred(v):
            return t
    return None

def roles_has(v, role):
    return v is not None and role in v.split(',')

def rel(x, t0):
    return None if x is None else round(x - t0, 1)

def card_states(A, t0, t1):
    """first stable back / face time per slot; state per sample: 0 empty, 1 back, 2 face."""
    out = {}
    for k, n in enumerate(SLOTN):
        r = A[(A[:, 1] == k) & (A[:, 0] >= t0) & (A[:, 0] <= t1)]
        if not len(r):
            continue
        st = np.where(r[:, 2] < 60, 0, np.where(r[:, 3] > 45, 1, np.where(r[:, 3] < 40, 2, -1)))
        res = {}
        for s, name in ((1, 'back'), (2, 'face')):
            start = None
            for i in range(len(st)):
                if st[i] != s:
                    start = None; continue
                if start is None:
                    start = i
                if r[i, 0] - r[start, 0] >= 60:
                    res[name] = r[start, 0]; break
        out[n] = res
    return out


FLIP_WINDOW = (450, 40)  # a flip onset is looked for 450..40 ms before the face


def flip_onset(cues, face):
    """The nearest classified card-flip onset before `face`, or None."""
    hits = [t for t, _ in cues.get('cards_cardFlip', []) if face - FLIP_WINDOW[0] <= t <= face - FLIP_WINDOW[1]]
    return max(hits) if hits else None

def analyse(d):
    S = json.load(open(f'{d}/session.json'))
    log = S['obsLog']
    FT = S.get('frameTimes') or []
    ws = json.load(open(f'{d}/ws.private.json')) if os.path.exists(f'{d}/ws.private.json') else []
    A = np.load(f'{d}/card-features.npy') if os.path.exists(f'{d}/card-features.npy') else None
    T = np.load(f'{d}/thumbs.npy').astype(np.float32) if os.path.exists(f'{d}/thumbs.npy') else None
    Tts = np.load(f'{d}/thumbs-ts.npy') if T is not None else None
    AU = json.load(open(f'{d}/audio-cues.json')) if os.path.exists(f'{d}/audio-cues.json') else None
    rs = [r for r in S['rounds'] if r.get('commit') and not r.get('error')]
    allc = [r['commit'] for r in S['rounds'] if r.get('commit')]
    for r in rs:
        t0 = r['commit']; nxt = [c for c in allc if c > t0]; t1 = (nxt[0] - 50) if nxt else t0 + 40000
        o = {'session': os.path.basename(d.rstrip('/')), 'device': DEV, 'mode': S['mode'], 'round': r['round'],
             'winner_banner': r.get('winner'), 'win_message': r.get('winMessage'), 'balance_before': r.get('balanceBefore'), 'balance_after': r.get('balanceAfter')}
        # server
        gr = None
        for t, dirn, p in ws:
            if dirn == 'in' and t0 - 200 <= t <= t1 and ('"GameResult"' in p or 'GameResult' in p[:200]):
                try:
                    m = json.loads(p); det = m['payload'].get('details', m['payload'].get('args', {}))
                except Exception:
                    continue
                if 'result' in det:
                    gr = (t, det); break
        b = {}
        if gr:
            t, det = gr; res = det['result']; cd = res.get('cardsDealt', {})
            o['cards'] = {k: v['card'] for k, v in cd.items()}
            o['n_cards'] = len(cd); o['player_cards'] = sum(1 for k in cd if k[0] == 'P'); o['banker_cards'] = sum(1 for k in cd if k[0] == 'B')
            o['winner'] = res.get('winner'); o['natural'] = res.get('natural'); o['player_score'] = res.get('playerScore'); o['banker_score'] = res.get('bankerScore')
            o['player_pair'] = res.get('playerPair'); o['banker_pair'] = res.get('bankerPair')
            o['payouts'] = det.get('payouts'); o['winType'] = det.get('winType')
            b['server_result'] = t
        sent = next((t for t, dirn, p in ws if dirn == 'out' and t0 - 50 <= t <= t0 + 3000 and ('PlayGame' in p or 'FreeGame' in p or 'Free' in p[:300])), None)
        b['request_sent'] = sent
        b['footer_out_start'] = first(log, 'w:undo-button', t0, t1, lambda v: v is None or opv(v) < 0.99)
        b['footer_out_end'] = first(log, 'w:undo-button', t0, t1, lambda v: v is None or opv(v) <= 0.0)
        b['roads_hidden'] = first(log, 'roles', t0, t1, lambda v: v is not None and not roles_has(v, 'playerWins'))
        b['winner_in'] = first(log, 'w:game-result-winner', t0, t1, lambda v: v is not None)
        b['winner_out'] = first(log, 'w:game-result-winner', (b['winner_in'] or t1), t1, lambda v: v is None)
        b['win_message_in'] = first(log, 'w:winning-message', t0, t1, lambda v: v is not None)
        b['win_message_out'] = first(log, 'w:winning-message', (b['win_message_in'] or t1), t1, lambda v: v is None)
        b['last_win_title'] = first(log, 'totalTitle', t0 + 200, t1, lambda v: v is not None and 'LAST' in v.upper())
        b['total_changed'] = first(log, 'total', t0 + 200, t1, lambda v: True)
        b['balance_changed'] = first(log, 'balance', t0 + 200, t1, lambda v: True)
        b['rebet_label'] = first(log, 'button', (b['winner_in'] or t0) , t1, lambda v: v in ('REBET',))
        b['button_label_back'] = first(log, 'button', (b['winner_in'] or t0), t1, lambda v: v in ('REBET', 'DEAL'))
        b['roads_back'] = first(log, 'roles', (b['winner_in'] or t1), t1, lambda v: roles_has(v, 'playerWins'))
        b['footer_in_start'] = first(log, 'w:undo-button', (b['winner_in'] or t1), t1, lambda v: v is not None and opv(v) > 0)
        b['bets_open'] = first(log, 'w:undo-button', (b['winner_in'] or t1), t1, lambda v: v is not None and opv(v) >= 0.99)
        if A is not None:
            cs = card_states(A, t0, t1)
            for n, v in cs.items():
                for k2, tt in v.items():
                    b[f'card_{n}_{k2}'] = tt
        if T is not None and b.get('winner_in'):
            ib = np.where((Tts > t0 - 600) & (Tts <= t0))[0]
            idl = np.where((Tts > b['winner_in'] - 700) & (Tts < b['winner_in'] - 100))[0]
            if len(ib) and len(idl):
                rb = T[ib].mean(0); rd = T[idl].mean(0)
                m = np.where((Tts > t0) & (Tts < t1))[0]
                pr = [(Tts[k], np.abs(T[k] - rb).mean() / (np.abs(T[k] - rb).mean() + np.abs(T[k] - rd).mean() + 1e-6)) for k in m]
                st_ = next((t for t, q in pr if q > 0.15), None)
                en_ = next((t for t, q in pr if st_ and t > st_ and q > 0.95), None)
                rs_ = next((t for t, q in pr if t > b['winner_in'] and q < 0.85), None)
                re_ = next((t for t, q in pr if rs_ and t > rs_ and q < 0.08), None)
                b.update({k: v for k, v in (('cam_to_deal_start', st_), ('cam_to_deal_end', en_), ('cam_return_start', rs_), ('cam_return_end', re_)) if v})
        if AU:
            ons = sorted(t for k, v in AU.items() if not k.startswith('_') for t, _ in v)
            near = lambda lo, hi: next((t for t in ons if lo <= t <= hi), None)
            for n in SLOTN:
                f = b.get(f'card_{n}_face')
                if f:
                    a = flip_onset(AU, f)
                    if a is not None: b[f'audio_flip_onset_{n}'] = a
            if b.get('winner_in'):
                a = [t for t in ons if b['winner_in'] - 300 <= t <= b['winner_in'] + 600]
                if a: b['audio_onset_at_result'] = a[0]
            if b.get('winner_out'):
                a = [t for t in ons if b['winner_out'] - 100 <= t <= b['winner_out'] + 1200]
                if a: b['audio_onset_collect'] = a[0]
        if AU and False:
            for cue, hits in AU.items():
                if cue.startswith('_'):
                    continue
                hs = [t for t, s in hits if t0 - 200 <= t <= t1]
                if hs:
                    o.setdefault('audio', {})[cue] = [rel(t, t0) for t in hs]
        ftr = np.array([t for t in FT if t0 <= t <= (b.get('bets_open') or t0 + 15000)])
        if len(ftr) > 2:
            g = np.diff(ftr); o['frame_ms'] = {'p50': round(float(np.median(g)), 1), 'p90': round(float(np.percentile(g, 90)), 1), 'max': round(float(g.max()), 1)}
        o['beats'] = {k: rel(v, t0) for k, v in b.items() if v is not None}
        print(json.dumps(o))

if __name__ == '__main__':
    DEV = sys.argv[1]
    for d in sys.argv[2:]:
        analyse(d)
