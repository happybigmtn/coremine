"""Dragon Tiger REA: per-round beats from one session (DOM observer log, video measures, audio cues).

Anchors (all ms):
  commit     = the DEAL (or free-hand) input's epoch time (driver log);
  deal_start = the first slideCardFromShoe cue minus the audio chain latency (the deal sequence and
               the camera's flight start together; the camera's 1 s ease-in-out keeps its first ~0.3 s
               under the video motion threshold, so video onset is reported separately). Admitted only
               from a complete ordered card sequence (bet hand: Dragon slide, Dragon flip, Tiger slide,
               Tiger flip; free hand: Dragon slide, Tiger slide): a partial sequence cannot say which
               card a lone cue belongs to, so the round keeps its other beats, its card cues stay
               unassigned (card_cues_detected) and it is excluded from the deal-anchored bands.
Audio cue times are corrected by the session's chain latency: the median of (tap(dealNow) onset - DEAL
input) over the session's rounds, since the reference plays `dealNow` synchronously in the DEAL
handler. The raw onsets are kept as well.
Usage: python analyse.py SESSION_DIR [--free] -> SESSION_DIR/beats.jsonl
"""
import json, sys, numpy as np

# The version every record carries. 2026-10-21: the campaign's first analysis. 2026-10-22.dt19: a
# deal-start anchor needs the whole ordered card sequence; a free hand's window runs to the next input.
TOOLS_VERSION = '2026-10-22.dt19'
CARDS = ('slide_dragon', 'flip_dragon', 'slide_tiger', 'flip_tiger')
UNANCHORED = ('hud_out_start', 'hud_out_end', 'tap_dealNow')

def card_sequence_refusal(sd, fd, st, ft, free=False):
    """Why the assigned card cues are not a complete ordered sequence, or None when they are."""
    need = (sd, st) if free else (sd, fd, st, ft)
    if any(t is None for t in need):
        return 'incomplete card cue sequence (' + ', '.join(k for k, t in zip(('slide_dragon', 'slide_tiger') if free else CARDS, need) if t is None) + ' not detected)'
    if any(a >= b for a, b in zip(need, need[1:])):
        return 'card cues out of order'
    return None

def exclude(rec, reason):
    """Unassign a round's card cues and drop its deal anchor, keeping every other beat."""
    au = rec['audio']
    rec['card_cues_detected'] = {'slides': [au[k] for k in ('slide_dragon', 'slide_tiger') if au.get(k) is not None],
                                 'flips': [au[k] for k in ('flip_dragon', 'flip_tiger') if au.get(k) is not None]}
    for k in CARDS:
        au[k] = None
        if k in rec.get('from_cam_in_start', {}): rec['from_cam_in_start'][k] = None
    rec['deal_start'] = None
    rec['deal_start_source'] = f'excluded: {reason}; not a verified Dragon deal start, so the round is left out of the deal-anchored bands'
    rec.pop('from_deal_start', None)

def reanchor(rec):
    """Apply the admission rule to a committed round record (no capture needed): a round whose
    recorded card cues are not a complete ordered sequence loses its deal anchor."""
    au = rec['audio']
    reason = card_sequence_refusal(*(au.get(k) for k in CARDS), free=rec['free'])
    if reason and any(au.get(k) is not None for k in CARDS): exclude(rec, reason)
    rec['tools_version'] = TOOLS_VERSION
    return rec

def segs(frames, t0, t1, th=.08, gap=180):
    out = []; cur = None
    for t, m, *_ in frames:
        if t is None or t < t0 or t > t1: continue
        if m >= th:
            if cur and t - cur[1] <= gap: cur[1] = t
            else:
                if cur: out.append(cur)
                cur = [t, t]
    if cur: out.append(cur)
    return [s for s in out if s[1] - s[0] >= 120]

def first(log, t0, key, pred, t1=1e18):
    for t, k, v in log:
        if k == key and t0 < t < t1 and pred(v): return t
    return None

def roles_change(log, t0, role, appear, t1=1e18):
    prev = None
    for t, k, v in log:
        if k != 'roles': continue
        s = set((v or '').split(','))
        if t > t0 and t < t1 and prev is not None:
            if appear and role in s and role not in prev: return t
            if not appear and role not in s and role in prev: return t
        prev = s
    return None

def analyse(d, free=False):
    S = json.load(open(f'{d}/session.json'))
    try: V = json.load(open(f'{d}/video-measures.json'))['frames']
    except FileNotFoundError: V = []
    try: A = json.load(open(f'{d}/audio-cues.json'))['cues']
    except FileNotFoundError: A = []
    log = sorted(S['obsLog'], key=lambda x: x[0])
    rounds = [r for r in S['rounds'] if not r.get('error') and r.get('deal')]
    ref = 'clickUIButton' if free else 'tap(dealNow)'  # free hands play no dealNow tap; the +1 press plays clickUIButton
    lat = [next((t for t, c, _ in A if c == ref and 0 < t - r['deal'] < 600), None) for r in rounds]
    lat = [l - r['deal'] for l, r in zip(lat, rounds) if l]
    L = float(np.median(lat)) if lat else None
    out = []
    for i, r in enumerate(rounds):
        # a bet hand's window closes 1.5 s before the next DEAL (the REBET preparation); a free hand has
        # no preparation, so its window runs to the next input and keeps the HUD return
        c = r['deal']; nxt = rounds[i + 1]['deal'] - (0 if free else 1500) if i + 1 < len(rounds) else c + 20000
        rec = {'session': d.rstrip('/').split('/')[-1], 'round': r['round'], 'device': S['device'], 'free': free, 'commit': c, 'audio_latency_ms': L, 'tools_version': TOOLS_VERSION}
        rel = lambda t: None if t is None else round(t - c, 1)
        dom = {}
        dom['hud_out_start'] = rel(first(log, c, 'op:spin-button', lambda v: v is not None and not v.startswith('1.00')))
        dom['hud_out_end'] = rel(first(log, c, 'op:spin-button', lambda v: v is not None and v.startswith('0.00')))
        dom['roads_out_end'] = rel(roles_change(log, c, 'Bead-road', False, nxt))
        rt = first(log, c, 'op:game-result', lambda v: v is not None, nxt)
        dom['result_tile'] = rel(rt)
        dom['winner_label'] = rel(roles_change(log, c, 'game-result-winner', True, nxt))
        dom['last_win_title'] = rel(first(log, c, 'totalTitle', lambda v: v and 'LAST' in v, nxt))
        dom['balance_update'] = rel(first(log, c + 300, 'balance', lambda v: True, nxt))
        dom['count_increment'] = rel(first(log, c, 'count', lambda v: True, nxt))
        dom['win_message_gone'] = rel(first(log, rt or c, 'op:winning-message-wrapper', lambda v: v is None, nxt)) if rt else None
        dom['result_tile_gone'] = rel(first(log, rt or c, 'op:game-result', lambda v: v is None, nxt)) if rt else None
        reb = first(log, c, 'deal', lambda v: v == 'REBET', nxt)
        dom['rebet_label'] = rel(reb)
        dom['hud_in_start'] = rel(roles_change(log, (rt or c), 'spin-button', True, nxt))
        dom['hud_in_end'] = rel(first(log, (rt or c), 'op:spin-button', lambda v: v is not None and v.startswith('1.00'), nxt))
        dom['roads_in'] = rel(roles_change(log, (rt or c), 'Bead-road', True, nxt))
        res = [v for t, k, v in log if k == 'result' and c < t < nxt and v]
        rec['result_text'] = res[-1] if res else None
        # audio
        cues = [(t, cu) for t, cu, _ in A if c - 200 < t < nxt]
        corr = lambda t: None if t is None or L is None else round(t - c - L, 1)
        def nth(name, n=0, after=c):
            xs = [t for t, cu in cues if cu == name and t > after]
            return xs[n] if len(xs) > n else None
        au = {}
        tp = next((t for t, cu in cues if cu == 'tap(dealNow)' and 0 < t - c < 600), None)
        au['tap_dealNow'] = corr(tp) if not free else None
        # card cues by sequence: Dragon flip = first flip after commit; Tiger flip = the next flip within
        # 1.5 s; each slide = the last slide in the 900 ms before its flip (and after the previous flip).
        flips = [t for t, cu in cues if cu == 'cardFlip' and t > c]; slides = [t for t, cu in cues if cu == 'slideCardFromShoe' and t > c]
        fd = flips[0] if flips else None
        ft = next((t for t in flips[1:] if fd and t - fd < 1500), None)
        sd = max([t for t in slides if fd and fd - 900 < t < fd], default=None)
        st_ = max([t for t in slides if fd and ft and fd < t < ft], default=None)
        if free:  # face-up deal (DealAndOpen): two slides, no flips
            sd = slides[0] if slides else None; st_ = next((t for t in slides[1:] if sd and t - sd < 1500), None)
        au['slide_dragon'], au['flip_dragon'], au['slide_tiger'], au['flip_tiger'] = corr(sd), corr(fd), corr(st_), corr(ft)
        au['cards_in_holder'] = corr(nth('cardsInHolder'))
        vo = [(t, cu) for t, cu in cues if cu.startswith('voice_') and cu != 'voice_placeBets' and t > (ft or fd or c)]
        au['voice'] = corr(vo[0][0]) if vo else None; rec['voice'] = vo[0][1] if vo else None
        au['post_voice_cue'] = corr(nth('clickingFail', 0, vo[0][0])) if vo else None
        au['collect_cards'] = corr(nth('moveDeckShort'))
        au['chipstack'] = corr(nth('chipstack'))
        rec['audio_cues'] = [[round(t - c, 1), cu] for t, cu in cues]
        # video
        vid = {}
        sg = segs(V, c + 150, nxt)
        if sg and not free:
            vid['cam_in_start'], vid['cam_in_end'] = rel(sg[0][0]), rel(sg[0][1])
            if len(sg) > 1: vid['cam_out_start'], vid['cam_out_end'] = rel(sg[-1][0]), rel(sg[-1][1])
            # winning-side felt turns gold in the dealing view (baseline ~0 there)
            # the winner's felt art lights up in the dealing view (baseline ~0 there): Dragon red (left), Tiger gold (right)
            t_end = sg[-1][0] if len(sg) > 1 else nxt
            for name, j in (('red_L', 4), ('gold_R', 3)):
                on = next((x[0] for x in V if x[0] and len(x) > j and sg[0][1] < x[0] < t_end and x[j] > .03), None)
                vid[name] = rel(on)
        rec['dom'], rec['audio'], rec['video'] = dom, au, vid
        txt = (rec['result_text'] or '').upper(); vv = rec.get('voice') or ''
        win = 'dragon' if ('DRAGON' in txt or 'dragon' in vv) else 'tiger' if ('TIGER' in txt or 'tiger' in vv) else None
        vid['highlight_on'] = vid.get('red_L') if win == 'dragon' else vid.get('gold_R') if win == 'tiger' else None
        reason = card_sequence_refusal(sd, fd, st_, ft, free)
        if reason and (sd is not None or fd is not None or st_ is not None or ft is not None): exclude(rec, reason)
        ds = au['slide_dragon']
        rec['deal_start'] = ds
        if ds is not None:
            rec['deal_start_source'] = 'audio slide_dragon (latency-corrected)'
            rec['from_deal_start'] = {k: (None if v is None else round(v - ds, 1)) for grp in (dom, au, vid) for k, v in grp.items() if k not in UNANCHORED}
        elif 'card_cues_detected' not in rec:
            rec['deal_start_source'] = 'missing: no card cue detected; round excluded from deal-anchored bands'
        ci = vid.get('cam_in_start')
        if ci is not None:  # second anchor for every device (phones run with music on, so no audio anchor there)
            rec['from_cam_in_start'] = {k: (None if v is None else round(v - ci, 1)) for grp in (dom, au, vid) for k, v in grp.items() if k not in UNANCHORED}
        out.append(rec)
    with open(f'{d}/beats.jsonl', 'w') as f:
        for x in out: f.write(json.dumps(x) + '\n')
    return out

if __name__ == '__main__':
    o = analyse(sys.argv[1], '--free' in sys.argv)
    for x in o: print(x['round'], x['result_text'], x['voice'], 'deal_start', x['deal_start'], 'tile', x['dom']['result_tile'], 'rebet', x['dom']['rebet_label'])
