"""aggregate.py ROUNDS.jsonl OUT_DISTRIBUTIONS.json OUT_CADENCE.json -- distributions and the frozen cadence bands.
Rows of the cadence table: (device, mode, beat, branch) with n, min, p10, median, p90, max, mean, sd, the anchor the
beat is measured from, and a tolerance (DOM 50 ms, server 50 ms, video 100 ms, audio 150 ms; precedent CM-36 Q5).

Revised 2026-10-22 after the Codex reviews of cbe88eec and be31aa13 (the version that produced the first bands is
at commit 1d75e14d):
- card detections are validated against the round's decoded hand and the configured reveal order before they are
  admitted; rejected detections are kept, with reasons, in distributions.json `quarantined`;
- DOM beats read from elements the observer discovered (and noticed gone) only every twelfth frame are seen up to
  eleven frames late; each such observation is widened on the side the delay can hide (an estimate: eleven frames
  at its round's p90 frame interval), the band covers the widened observations, and the row records the largest
  widening as `sampling_uncertainty_ms`;
- the flip-sound rows are withdrawn from the frozen bands: analyse.py chose the onset nearest an assumed 230 ms
  lead from every onset, so they do not establish a measurement (kept in distributions.json, flagged).
Revised again after the Codex review of 3179f87e: `result_after_last_face` is measured only from the decoded hand's
final face (B3, else P3, else B2) and omitted when that face is absent or quarantined, never from an earlier card;
free hands are validated, and their flips chained, in the free deal order P1, B1, P2, B2, P3, B3.
An existing OUT_CADENCE file keeps its descriptive header; only the computed keys are replaced."""
import json, sys, os, collections
import numpy as np

SRC = lambda b: 'video' if b.startswith(('card_', 'cam_', 'result_after')) else 'audio' if b.startswith(('audio_', 'flip_sound', 'result_sound', 'collect_sound')) else 'server' if b.startswith(('server', 'request')) else 'dom'
TOL = {'dom': 50, 'video': 100, 'audio': 150, 'server': 50}

# The configured reveal order (configured.json round_choreography.standard_desktop): four backs, four opens, the
# third cards' backs, their opens, then the result banner.
CARD_ORDER = ['card_P1_back', 'card_B1_back', 'card_P2_back', 'card_B2_back',
              'card_P1_face', 'card_P2_face', 'card_B1_face', 'card_B2_face',
              'card_P3_back', 'card_B3_back', 'card_P3_face', 'card_B3_face']
# Free hands (configured.json round_choreography.free): each card dealt face up in turn, P1, B1, P2, B2, P3, B3.
FREE_DEAL = ['P1', 'B1', 'P2', 'B2', 'P3', 'B3']
FREE_CARD_ORDER = [f'card_{n}_{s}' for n in FREE_DEAL for s in ('back', 'face')]
# Visible card events chained by the `*_after_*` intervals.
FACE_CHAIN = ['card_P1_face', 'card_P2_face', 'card_B1_face', 'card_B2_face', 'card_P3_back', 'card_B3_back', 'card_P3_face', 'card_B3_face']
FREE_FACE_CHAIN = [f'card_{n}_face' for n in FREE_DEAL]


def card_order(o):
    return FREE_CARD_ORDER if o.get('mode') == 'free' else CARD_ORDER


def final_face(o):
    """The face the decoded hand reveals last (B3, else P3, else B2, in both deal orders); None when the hand was
    not decoded (the free hidden hand)."""
    cards = o.get('cards') or {}
    nb = sum(1 for k in cards if k.startswith('B')) or o.get('banker_cards') or 0
    np_ = sum(1 for k in cards if k.startswith('P')) or o.get('player_cards') or 0
    if not (nb and np_):
        return None
    return 'card_B3_face' if nb >= 3 else 'card_P3_face' if np_ >= 3 else 'card_B2_face'

# DOM beats whose element the observer (as run) discovered, and noticed gone, only every twelfth frame.
COARSE_DOM = {'footer_out_start', 'footer_out_end', 'roads_hidden', 'winner_in', 'winner_out', 'win_message_in',
              'win_message_out', 'roads_back', 'footer_in_start', 'bets_open'}
DISCOVERY_FRAMES = 11
WITHDRAWN = ('audio_flip_onset_', 'flip_sound_lead_')


def validate_cards(o):
    """Card beats consistent with the decoded hand and the configured order; returns (beats, quarantined).
    A beat for a card not in the decoded hand is rejected (hands decoded without cards, the free hidden hand, are
    not checked for membership); a face after the result banner is rejected;
    of the rest, the largest set in configured order (by time) is kept and every other card beat rejected.
    The configured order is the paid reveal order, or the free deal order for free hands."""
    b = dict(o['beats']); bad = []
    CARD_ORDER = card_order(o)
    cards = o.get('cards')
    for k in list(b):
        if not k.startswith('card_'):
            continue
        slot = k.split('_')[1]
        if cards and slot not in cards:
            bad.append({'beat': k, 'ms': b.pop(k), 'reason': f'{slot} not in the decoded hand'})
    win = b.get('winner_in')
    if win is not None:
        for k in [k for k in CARD_ORDER if k in b and b[k] > win]:
            bad.append({'beat': k, 'ms': b.pop(k), 'reason': 'after the result banner (winner_in %s)' % win})
    present = sorted((b[k], CARD_ORDER.index(k)) for k in CARD_ORDER if k in b)
    # longest chain whose configured index never decreases as time increases
    best = [1] * len(present); prev = [-1] * len(present)
    for i in range(len(present)):
        for j in range(i):
            if present[j][1] <= present[i][1] and best[j] + 1 > best[i]:
                best[i] = best[j] + 1; prev[i] = j
    keep = set()
    if present:
        i = max(range(len(present)), key=lambda x: best[x])
        while i != -1:
            keep.add(CARD_ORDER[present[i][1]]); i = prev[i]
    for t, idx in present:
        k = CARD_ORDER[idx]
        if k not in keep:
            bad.append({'beat': k, 'ms': b.pop(k), 'reason': 'out of the configured reveal order'})
    return b, bad


def coarse_uncertainty(o):
    fm = o.get('frame_ms') or {}
    return round(DISCOVERY_FRAMES * fm['p90'], 1) if fm.get('p90') else None


def derived(o, b=None, ends=None):
    """{(beat, anchor): ms}; `ends`, when given, receives {(beat, anchor): (start beat, end beat)}."""
    b = dict(o['beats'] if b is None else b); d = {}
    ends = {} if ends is None else ends
    for k, v in b.items():
        d[(k, 'commit')] = v; ends[(k, 'commit')] = ('commit', k)
    g = lambda k: b.get(k)
    def put(name, anchor, a, z):
        if g(a) is not None and g(z) is not None: d[(name, anchor)] = round(g(z) - g(a), 1); ends[(name, anchor)] = (a, z)
    put('cam_to_deal_duration', 'cam_to_deal_start', 'cam_to_deal_start', 'cam_to_deal_end')
    put('cam_return_duration', 'cam_return_start', 'cam_return_start', 'cam_return_end')
    put('cam_return_start', 'winner_out', 'winner_out', 'cam_return_start')
    for n in ['P1', 'P2', 'B1', 'B2', 'P3', 'B3']:
        put(f'flip_sound_lead_{n}', f'audio_flip_onset_{n}', f'audio_flip_onset_{n}', f'card_{n}_face')
    put('result_sound', 'winner_in', 'winner_in', 'audio_onset_at_result')
    put('collect_sound', 'winner_out', 'winner_out', 'audio_onset_collect')
    put('server_latency', 'request_sent', 'request_sent', 'server_result')
    put('footer_out_duration', 'footer_out_start', 'footer_out_start', 'footer_out_end')
    put('winner_hold', 'winner_in', 'winner_in', 'winner_out')
    put('credit', 'winner_in', 'winner_in', 'balance_changed') if o.get('bettor') in ('win', 'push') else None
    put('last_win_title', 'winner_in', 'winner_in', 'last_win_title')
    put('rebet_label', 'winner_out', 'winner_out', 'button_label_back')
    put('roads_back', 'winner_out', 'winner_out', 'roads_back')
    put('footer_in_start', 'winner_out', 'winner_out', 'footer_in_start')
    put('bets_open', 'winner_out', 'winner_out', 'bets_open')
    put('footer_in_duration', 'footer_in_start', 'footer_in_start', 'bets_open')
    # cards: flips relative to the previous visible card event, and the result relative to the decoded hand's final
    # face (omitted when that face is absent or quarantined: an earlier card is never substituted)
    order = FREE_FACE_CHAIN if o.get('mode') == 'free' else FACE_CHAIN
    seq = [k for k in order if g(k) is not None]
    for a, z in zip(seq, seq[1:]):
        d[(z + '_after_' + a.replace('card_', ''), a)] = round(g(z) - g(a), 1); ends[(z + '_after_' + a.replace('card_', ''), a)] = (a, z)
    last = final_face(o)
    if last and g(last) is not None and g('winner_in') is not None:
        d[('result_after_last_face', 'last_face')] = round(g('winner_in') - g(last), 1)
        ends[('result_after_last_face', 'last_face')] = (last, 'winner_in')
    return d


def widened(start, end, v, u):
    """(lo, hi) of the true value: a late-seen end makes the measure long, a late-seen start makes it short."""
    return (round(v - u * (end in COARSE_DOM), 1), round(v + u * (start in COARSE_DOM), 1))


def stats(v):
    a = np.array(v, float)
    return {'n': len(a), 'min': round(a.min(), 1), 'p10': round(np.percentile(a, 10), 1), 'median': round(np.median(a), 1), 'p90': round(np.percentile(a, 90), 1), 'max': round(a.max(), 1), 'mean': round(a.mean(), 1), 'sd': round(a.std(ddof=1), 1) if len(a) > 1 else 0.0}


def plausible(beat, v):
    if '_after_' in beat and beat.startswith('card_'): return 150 <= v <= 2000
    if beat == 'cam_to_deal_duration': return 800 <= v <= 3000
    if beat == 'result_after_last_face': return -100 <= v <= 1500
    return True


def aggregate(rows):
    excluded = []; quarantined = []
    groups = collections.defaultdict(list)
    unc = collections.defaultdict(list)
    fpg = collections.defaultdict(list)
    all_unc = [u for u in (coarse_uncertainty(o) for o in rows) if u is not None]
    fallback_unc = max(all_unc) if all_unc else 0.0
    for o in rows:
        if (o.get('frame_ms') or {}).get('p50', 0) > 100:
            excluded.append({'session': o['session'], 'round': o['round'], 'reason': 'stalled renderer: frame p50 %s ms' % o['frame_ms']['p50']}); continue
        w = o.get('winner'); bet = 'Player' if o['mode'] == 'paid' else None
        o['bettor'] = None if not bet else ('push' if w == 'Tie' else 'win' if w == bet else 'loss')
        beats, bad = validate_cards(o)
        for q in bad:
            quarantined.append({'session': o['session'], 'round': o['round'], 'device': o['device'], 'mode': o['mode']} | q)
        u = coarse_uncertainty(o)
        u = fallback_unc if u is None else u
        branches = ['all', f"cards{o.get('n_cards')}", f"winner-{(w or '?').lower()}"]
        if o['bettor']: branches.append('bettor-' + o['bettor'])
        if o.get('natural'): branches.append('natural')
        ends = {}
        for (beat, anchor), v in derived(o, beats, ends).items():
            if not plausible(beat, v): continue
            for br in branches:
                key = (o['device'], o['mode'], beat, anchor, br)
                groups[key].append(v)
                unc[key].append(widened(*ends[(beat, anchor)], v, u))
                if o.get('frame_ms'): fpg[key].append((o['frame_ms']['p50'], v))
    dist = []
    for key, v in sorted(groups.items()):
        dev, mode, beat, anchor, br = key
        if len(v) < 2: continue
        s = stats(v); src = SRC(beat)
        row = {'device': dev, 'mode': mode, 'beat': beat, 'anchor': anchor, 'branch': br, 'source': src, **s}
        lo = min(w[0] for w in unc[key]); hi = max(w[1] for w in unc[key])
        su = max(max(v_ - w[0], w[1] - v_) for v_, w in zip(v, unc[key]))
        if su > 0:
            row['sampling_uncertainty_ms'] = round(su, 1); row['widened_range'] = [lo, hi]
        if beat.startswith(WITHDRAWN):
            row['withdrawn'] = 'onset chosen nearest an assumed 230 ms lead from every onset; not a flip-cue measurement'
        pts = fpg.get(key, [])
        if len(pts) >= 8:
            x = np.array([p[0] for p in pts]); y = np.array([p[1] for p in pts])
            if x.std() > 3:
                b1, b0 = np.polyfit(x, y, 1); res = y - (b0 + b1 * x)
                row['frame_regression'] = {'slope_ms_per_ms_frame': round(float(b1), 2), 'at_16_7ms_frames': round(float(b0 + b1 * 16.7), 1), 'resid_sd': round(float(res.std(ddof=2)), 1), 'frame_p50_range': [round(float(x.min()), 1), round(float(x.max()), 1)]}
        dist.append(row)
    # frozen bands: one row per (device, mode, beat, anchor, branch) with n >= 3, not withdrawn;
    # band = [min - tol, max + tol], over the widened observations where the row has sampling uncertainty
    bands = []
    for r in dist:
        if r['n'] < 3 or 'withdrawn' in r: continue
        tol = TOL[r['source']]; su = r.get('sampling_uncertainty_ms', 0); lo, hi = r.get('widened_range', (r['min'], r['max']))
        band = {k: r[k] for k in ('device', 'mode', 'beat', 'anchor', 'branch', 'source', 'n', 'min', 'median', 'max')} | {'tolerance_ms': tol}
        if su:
            band['sampling_uncertainty_ms'] = su
        band['band_ms'] = [round(lo - tol, 1), round(hi + tol, 1)]
        bands.append(band)
    return {'rounds': len(rows), 'excluded': excluded, 'quarantined': quarantined, 'rows': dist}, bands


def main(src, out_dist, out_bands):
    rows = [json.loads(l) for l in open(src)]
    dist, bands = aggregate(rows)
    json.dump(dist, open(out_dist, 'w'), indent=1)
    head = json.load(open(out_bands)) if os.path.exists(out_bands) else {}
    head['excluded_rounds'] = dist['excluded']
    head['quarantined_card_detections'] = len(dist['quarantined'])
    head['withdrawn_beats'] = [p + '*' for p in WITHDRAWN]
    head['bands'] = bands
    json.dump(head, open(out_bands, 'w'), indent=1)
    print('rows', len(dist['rows']), 'bands', len(bands), 'quarantined', len(dist['quarantined']), file=sys.stderr)


if __name__ == '__main__':
    main(*sys.argv[1:4])
