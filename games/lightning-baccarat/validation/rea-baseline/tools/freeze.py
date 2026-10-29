"""Freeze the Lightning Baccarat cadence bands from per-round analysis files.

Usage: freeze.py OUT_CADENCE.json OUT_DISTRIBUTIONS.json DEVICE=analysis/a.jsonl[,b.jsonl] ... [--audio DEVICE=audio-a.jsonl,...]
       freeze.py OUT_CADENCE.json OUT_DISTRIBUTIONS.json --rounds rounds.jsonl [--keep-audio-from OLD_CADENCE.json,OLD_DISTRIBUTIONS.json] [--rejected rejected-rounds.jsonl]

Every beat is in ms from the commit (the DEAL press) unless its anchor says otherwise. A band is the
observed [min, max] with p10/median/p90 and n; a timing test passes when an EDGE beat falls inside
[min - tolerance, max + tolerance]. Branches split rounds where the reference's timing depends on
the outcome: the number of table cards (4, 5 or 6), and whether a Lightning card matched.

Admission (LB-CX, Codex d2511838): a round's reconstructed hand must pass `validate_hand` before it
feeds a hand-dependent beat (landings, reveals, third cards, strike, result after the last reveal,
the deal interval) or a hand branch (cardsN, matched/unmatched). From LB-CX3 (Codex c447b6ae) that
includes third-card eligibility, mirrored from src/baccarat/rules.rs and cross-checked against Rust. A round whose Lightning list is not
clean (`lightning_clean`) is excluded entirely. Rejected rounds and their reasons are written with
`--rejected`. Standard library only (numpy's default linear percentile, population sd).
"""
import json
import math
import statistics
import sys
from types import SimpleNamespace

TOL = {'dom': 50, 'scene': 100, 'audio': 150}
# (cue, beat, kind, anchor, how) -- how: key in the round record, or a lambda over it
def D(a, b):
    return lambda r: (r[b] - r[a]) if r.get(a) is not None and r.get(b) is not None else None
BEATS = [
    ('Commit', 'hud_out_start', 'dom', 'commit', 'hud_out_start'),
    ('Commit', 'hud_out_end', 'dom', 'commit', 'hud_out_end'),
    ('Commit', 'roads_out_end', 'dom', 'commit', 'roads_out_end'),
    ('Lightning cards', 'lightning_first', 'scene', 'commit', 'lightning_first'),
    ('Lightning cards', 'lightning_last_settled', 'scene', 'commit', 'lightning_last_settled'),
    ('Lightning cards', 'lightning_reveal_duration', 'scene', 'duration', D('lightning_first', 'lightning_last_settled')),
    ('Lightning cards', 'lightning_per_card_interval', 'scene', 'duration', lambda r: lightning_interval(r)),
    ('Lightning cards', 'lightning_settle_duration', 'scene', 'duration', lambda r: lightning_settle(r)),
    ('Lightning cards', 'lightning_first_after_hud_out', 'scene', 'duration', D('hud_out_end', 'lightning_first')),
    ('Deal', 'deal_after_lightning', 'scene', 'duration', D('lightning_last_settled', 'deal_first_card')),
    ('Camera to dealing', 'cam_dealing_start', 'scene', 'commit', 'cam_dealing_start'),
    ('Camera to dealing', 'cam_dealing_end', 'scene', 'commit', 'cam_dealing_end'),
    ('Camera to dealing', 'cam_dealing_duration', 'scene', 'duration', D('cam_dealing_start', 'cam_dealing_end')),
    ('Deal', 'deal_first_card', 'scene', 'commit', 'deal_first_card'),
    ('Deal', 'land_p1', 'scene', 'commit', 'land_p1'),
    ('Deal', 'land_b1', 'scene', 'commit', 'land_b1'),
    ('Deal', 'land_p2', 'scene', 'commit', 'land_p2'),
    ('Deal', 'land_b2', 'scene', 'commit', 'land_b2'),
    ('Deal', 'deal_card_interval', 'scene', 'duration', lambda r: (r['land_b2'] - r['land_p1']) / 3 if r.get('land_b2') is not None and r.get('land_p1') is not None else None),
    ('Reveal', 'reveal_p1', 'scene', 'commit', 'reveal_p1'),
    ('Reveal', 'reveal_p2', 'scene', 'commit', 'reveal_p2'),
    ('Reveal', 'reveal_b1', 'scene', 'commit', 'reveal_b1'),
    ('Reveal', 'reveal_b2', 'scene', 'commit', 'reveal_b2'),
    ('Reveal', 'reveal_p1_after_land_b2', 'scene', 'duration', D('land_b2', 'reveal_p1')),
    ('Reveal', 'reveal_interval', 'scene', 'duration', lambda r: (r['reveal_b2'] - r['reveal_p1']) / 3 if r.get('reveal_b2') is not None and r.get('reveal_p1') is not None else None),
    ('Third card', 'land_third_player', 'scene', 'commit', 'land_third_player'),
    ('Third card', 'reveal_third_player', 'scene', 'commit', 'reveal_third_player'),
    ('Third card', 'land_third_banker', 'scene', 'commit', 'land_third_banker'),
    ('Third card', 'reveal_third_banker', 'scene', 'commit', 'reveal_third_banker'),
    ('Third card', 'third_after_reveal_b2', 'scene', 'duration', lambda r: (min(x for x in (r.get('land_third_player'), r.get('land_third_banker')) if x is not None) - r['reveal_b2']) if r.get('reveal_b2') is not None and (r.get('land_third_player') or r.get('land_third_banker')) else None),
    ('Lightning strike', 'strike', 'scene', 'commit', 'strike'),
    ('Result', 'result_banner', 'dom', 'commit', 'result_banner'),
    ('Result', 'result_after_last_reveal', 'dom', 'duration', lambda r: r['result_banner'] - max(x for x in r['reveals']) if r.get('result_banner') is not None and r.get('reveals') else None),
    ('Result', 'banner_full', 'dom', 'commit', 'banner_full'),
    ('Credit', 'credit_after_result', 'dom', 'duration', D('result_banner', 'credit')),
    ('Collection', 'cam_return_start_after_result', 'scene', 'duration', D('result_banner', 'cam_return_start')),
    ('Collection', 'gather_after_result', 'scene', 'duration', D('result_banner', 'gather_start')),
    ('Collection', 'banner_hold', 'dom', 'duration', D('result_banner', 'banner_out')),
    ('Camera to table', 'cam_win_start_after_result', 'scene', 'duration', D('result_banner', 'cam_win_start')),
    ('Camera to table', 'cam_win_duration', 'scene', 'duration', D('cam_win_start', 'cam_win_end')),
    ('Camera to table', 'cam_return_duration', 'scene', 'duration', D('cam_return_start', 'cam_return_end')),
    ('Bets open', 'rebet_label_after_result', 'dom', 'duration', D('result_banner', 'rebet_label')),
    ('Bets open', 'hud_in_after_result', 'dom', 'duration', D('result_banner', 'hud_in_start')),
    ('Bets open', 'bets_open_after_result', 'dom', 'duration', D('result_banner', 'bets_open')),
    ('Bets open', 'hud_in_duration', 'dom', 'duration', D('hud_in_start', 'bets_open')),
    ('Bets open', 'cycle', 'dom', 'commit', 'bets_open'),
]
CONFIG = {'desktop': {'cam_dealing_duration': {'value': 2000, 'source': 'cameraTargets.tableDealing.animateFrom.tableFocus.duration = 2 s (live camera manager, desktop controller, EASEINOUT)'},
                      'cam_return_duration': {'value': 1500, 'source': 'cameraTargets.tableFocus.animateFrom.tableDealing.duration = 1.5 s (desktop controller, EASEINOUT)'}},
          'portrait': {'cam_dealing_duration': {'value': 1000, 'source': 'cameraTargets.tableDealing.animateFrom.tableFocus.duration = 1 s (phone controller)'},
                       'cam_return_duration': {'value': 1500, 'source': 'cameraTargets.tableFocus.animateFrom.tableWin.duration = 1.5 s (phone controller)'}}}
CONFIG['small'] = CONFIG['desktop']


def lightning_interval(r):
    """Mean first-to-first interval between successive Lightning cards (sorted 'first' stamps)."""
    firsts = sorted(c['first'] for c in r.get('lightning') or [] if c.get('first') is not None)
    if len(firsts) < 2:
        return None
    return float(statistics.fmean(b - a for a, b in zip(firsts, firsts[1:])))


def lightning_settle(r):
    """Mean per-card settle time (settled - first) over the round's Lightning cards."""
    d = [c['settled'] - c['first'] for c in r.get('lightning') or [] if c.get('first') is not None and c.get('settled') is not None]
    return float(statistics.fmean(d)) if d else None


def percentile(a, q):
    """numpy.percentile's default (linear) on a sorted list."""
    k = (len(a) - 1) * q / 100
    f = math.floor(k); c = min(f + 1, len(a) - 1)
    return a[f] + (a[c] - a[f]) * (k - f)


def stats(v):
    a = sorted(float(x) for x in v)
    return {'n': len(a), 'min': round(a[0], 1), 'p10': round(percentile(a, 10), 1), 'median': round(percentile(a, 50), 1),
            'p90': round(percentile(a, 90), 1), 'max': round(a[-1], 1), 'mean': round(statistics.fmean(a), 1), 'sd': round(statistics.pstdev(a), 1)}


POINTS = {'A': 1, 'T': 0, 'J': 0, 'Q': 0, 'K': 0}


def points(card):
    rank = card[:-1]
    return POINTS[rank] if rank in POINTS else int(rank)


def validate_hand(r):
    """Reasons the round's reconstructed hand is not a Baccarat coup ([] when it is)."""
    out = []
    sides = r.get('deal_order_sides') or []
    if [s[:1].upper() for s in sides[:4]] != ['P', 'B', 'P', 'B']:
        out.append('opening sides not P,B,P,B')
    hands = r.get('hands') or {}
    p, b = hands.get('player') or [], hands.get('banker') or []
    if not (2 <= len(p) <= 3 and 2 <= len(b) <= 3):
        out.append('a hand holds fewer than 2 or more than 3 cards')
    table = r.get('table') or []
    if r.get('n_table_cards') != 4 + len(r.get('third_cards') or []) or len(table) != r.get('n_table_cards'):
        out.append('table card count != 4 + third cards')
    totals = r.get('totals') or {}
    try:
        computed = {'player': sum(map(points, p)) % 10, 'banker': sum(map(points, b)) % 10}
    except (ValueError, IndexError):
        computed = None
    if computed != {'player': totals.get('player'), 'banker': totals.get('banker')}:
        out.append('computed totals != recorded totals')
    tp, tb = totals.get('player'), totals.get('banker')
    if tp is not None and tb is not None:
        want = 'PLAYER' if tp > tb else 'BANKER' if tb > tp else 'TIE'
        if r.get('winner') != want:
            out.append('winner inconsistent with totals')
    lids = {c.get('id') for c in r.get('lightning') or []}
    if any(t.get('id') in lids for t in table):
        out.append('a table card carries a Lightning card id')
    if 2 <= len(p) <= 3 and 2 <= len(b) <= 3 and computed is not None:
        out += third_card_reasons(p, b)
    return out


def banker_draws(total, player_third):
    """src/baccarat/rules.rs:135-148 (banker_draw); player_third is the Player's third card's point value or None."""
    if player_third is None:
        return total <= 5
    return {0: True, 1: True, 2: True, 3: player_third != 8, 4: 2 <= player_third <= 7,
            5: 4 <= player_third <= 7, 6: 6 <= player_third <= 7}.get(total, False)


def third_card_reasons(player, banker):
    """Why these hands are not a shape the Rust dealer deals ([] when they are): src/baccarat/rules.rs:187-208
    (deal): a two-card 8 or 9 on either side ends the coup (:195); otherwise the Player draws on 0-5 and
    stands on 6-7 (:197), then the Banker follows banker_draw (:204). Cross-checked against Rust over every
    hand shape (third-card-shapes.json, tests/lightning_baccarat_rea_admission.rs)."""
    tp = sum(map(points, player[:2])) % 10
    tb = sum(map(points, banker[:2])) % 10
    if tp >= 8 or tb >= 8:
        return ['a natural was dealt a third card'] if len(player) > 2 or len(banker) > 2 else []
    out = []
    if tp <= 5 and len(player) == 2:
        out.append('Player stood on 0-5 without a natural')
    if tp >= 6 and len(player) == 3:
        out.append('Player drew on 6 or 7')
    third = points(player[2]) if len(player) == 3 else None
    draws = banker_draws(tb, third)
    if draws and len(banker) == 2:
        out.append('Banker stood where its table draws')
    if not draws and len(banker) == 3:
        out.append('Banker drew where its table stands')
    return out


def lightning_clean(r):
    """The Lightning list can be trusted for this round's hand-independent beats: its length matches
    the count, and the table list did not absorb Lightning meshes (a rejected hand with more than
    one table card wearing a Lightning card's face, as portrait-c1 r11). One shared settled stamp is
    not a defect: the phone settles the whole row at once (24 of 25 portrait rounds)."""
    cards = r.get('lightning') or []
    if len(cards) != r.get('n_lightning'):
        return False
    faces = {c.get('card') for c in cards}
    shared = sum(1 for t in r.get('table') or [] if t.get('card') in faces)
    return not (shared > 1 and validate_hand(r))


# Beats read from the reconstructed hand (the table cards' sides, order and faces)
HAND_BEATS = {'land_p1', 'land_b1', 'land_p2', 'land_b2', 'deal_card_interval', 'reveal_p1', 'reveal_p2', 'reveal_b1', 'reveal_b2',
              'reveal_p1_after_land_b2', 'reveal_interval', 'land_third_player', 'reveal_third_player', 'land_third_banker',
              'reveal_third_banker', 'third_after_reveal_b2', 'strike', 'result_after_last_reveal'}


def admit(rows):
    """Split one device's rounds: rows (hand-independent beats), hand_rows (also hand beats and
    hand branches), rejected [(round, reasons)] and stalled."""
    stalled = [r for r in rows if (r.get('bets_open') or 0) > 30000]
    base = [r for r in rows if not r.get('error') and r.get('result_banner') is not None and r not in stalled]
    rejected = []
    kept = []
    for r in base:
        reasons = validate_hand(r)
        if not lightning_clean(r):
            reasons = reasons + ['Lightning list not clean (count mismatch, or the table absorbed Lightning cards)']
            rejected.append((r, reasons)); continue
        if reasons:
            rejected.append((r, reasons))
        kept.append(r)
    hand = [r for r in kept if not validate_hand(r)]
    return SimpleNamespace(rows=kept, hand_rows=hand, rejected=rejected, stalled=stalled)


def branches(r, hand=True):
    yield 'all'
    yield f'lightning{r.get("n_lightning")}'
    if hand:
        yield f'cards{r.get("n_table_cards")}'
        yield 'matched' if any(r.get('matches', {}).values()) else 'unmatched'


def value(r, how):
    return how(r) if callable(how) else r.get(how)


def compute(dev, rows):
    """The non-audio rows, distributions and summary for one device."""
    adm = admit(rows)
    hand_keys = {id(r) for r in adm.hand_rows}
    beats = []; dd = {}
    for cue, beat, kind, anchor, how in BEATS:
        by = {}
        if dev == 'portrait' and beat == 'gather_after_result': continue  # the phone gather is not separable from the win camera move
        for r in (adm.hand_rows if beat in HAND_BEATS else adm.rows):
            v = value(r, how)
            if v is None: continue
            for b in branches(r, id(r) in hand_keys): by.setdefault(b, []).append(v)
        for b, vs in sorted(by.items()):
            if len(vs) < 3 or (b != 'all' and beat not in ('result_banner', 'cycle', 'bets_open_after_result', 'credit_after_result', 'cam_return_start_after_result', 'banner_hold', 'result_after_last_reveal', 'strike', 'lightning_last_settled', 'lightning_reveal_duration', 'cam_dealing_start')): continue
            if b.startswith('lightning') and beat not in ('lightning_last_settled', 'lightning_reveal_duration', 'cam_dealing_start', 'cycle'): continue
            if b.startswith('cards') and beat.startswith(('lightning', 'cam_dealing')): continue
            s = stats(vs); dd[f'{beat}/{b}'] = s
            row = {'cue': cue, 'beat': beat, 'branch': b, 'anchor': anchor, 'kind': kind, 'observed': {k: s[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL[kind]}
            if beat in CONFIG.get(dev, {}): row['configured'] = CONFIG[dev][beat]
            beats.append(row)
    oc = {}; nl = {}; nc = {}
    for r in adm.hand_rows:
        oc[r['winner']] = oc.get(r['winner'], 0) + 1
        nc[r['n_table_cards']] = nc.get(r['n_table_cards'], 0) + 1
    for r in adm.rows: nl[r['n_lightning']] = nl.get(r['n_lightning'], 0) + 1
    summary = {'rounds': len(adm.rows), 'hand_rounds': len(adm.hand_rows), 'outcomes': oc,
               'lightning_cards_per_round': {str(k): v for k, v in sorted(nl.items())}, 'table_cards_per_round': {str(k): v for k, v in sorted(nc.items())},
               'matched_rounds': sum(1 for r in adm.hand_rows if any(r['matches'].values())),
               'excluded_stalled_rounds': [f"{r.get('session')}/r{r['round']}" for r in adm.stalled],
               'rejected_hands': [{'round': f"{r.get('session')}/r{r['round']}", 'reasons': why, 'excluded': 'entirely' if r not in adm.rows else 'hand beats and hand branches'} for r, why in adm.rejected]}
    return beats, dd, summary, adm


def main():
    out_c, out_d = sys.argv[1], sys.argv[2]
    devs = {}; audio = {}; keep = None; rejected_out = None
    mode = devs
    args = iter(sys.argv[3:])
    for a in args:
        if a == '--audio': mode = audio; continue
        if a == '--rounds':
            for l in open(next(args)):
                r = json.loads(l); devs.setdefault(r['device'], []).append(r)
            continue
        if a == '--keep-audio-from':
            oc, od = next(args).split(','); keep = (json.load(open(oc)), json.load(open(od))); continue
        if a == '--rejected': rejected_out = next(args); continue
        k, v = a.split('=', 1)
        mode[k] = [json.loads(l) for f in v.split(',') for l in open(f)]
    cad = {'schema_version': 1, 'campaign': 'games-lightning-baccarat-rea (2026-10-21)', 'game': 'lightning-baccarat',
           'clock': 'ms; anchor commit = the DEAL press (input epoch stamp); DOM beats on the page clock; scene beats from the read-only 3D sampler (camera every frame, meshes every third frame); duration rows are differences inside one round',
           'tolerance_ms': TOL, 'check': 'a timing test passes when an EDGE beat falls inside [min - tolerance, max + tolerance] of its row',
           'admission': 'hand-dependent beats and the cardsN/matched/unmatched branches read only rounds whose reconstructed hand passes validate_hand (tools/freeze.py); a round whose Lightning list is not clean is excluded entirely; rejected rounds with reasons in rea-baseline/rejected-rounds.jsonl (LB-CX, 2026-10-22); validate_hand includes natural, Player and Banker third-card eligibility, cross-checked against src/baccarat/rules.rs deal (LB-CX3, 2026-10-22)',
           'playback_rates': {'offered': ['normal'], 'note': 'The demo offers no speed control: the client reads game_speed_mode and game_speed_mode_settings_<mode> from the served table config, and this table serves neither, so one Normal rate exists. The Help chapter for speed modes is disabled (overrideDefault SpeedMode false).'},
           'profiles': {'normal': {}}}
    dist = {'profiles': {'normal': {}}}
    rejected_all = []
    for dev, rows in devs.items():
        beats, dd, summary, adm = compute(dev, rows)
        rows = adm.hand_rows  # audio attribution reads hand beats
        rejected_all += [dict(device=dev, session=r.get('session'), round=r['round'], reasons=why, excluded=('entirely' if r not in adm.rows else 'hand beats and hand branches')) for r, why in adm.rejected]
        if keep is not None:
            old = keep[0]['profiles']['normal'].get(dev, {}).get('beats', [])
            for b in old:
                if b['kind'] == 'audio':
                    carried = '; carried from the 2026-10-21 freeze unrecomputed: the audio-*.jsonl inputs are on the REA host only (LB-CX)'
                    b = dict(b, note=b.get('note', '').replace(carried, '') + carried)
                    beats.append(b)
            for k, v in keep[1]['profiles']['normal'].get(dev, {}).items():
                if k.startswith('audio/'): dd[k] = v
        if dev in audio:
            # strong onsets (>= 90 MAD) attributed to the phase they fall in, then to the nearest
            # preceding visual beat (music bus muted sessions only)
            R = {(r.get('session'), r['round']): r for r in rows}
            near_beats = ['lightning_first', 'lightning_last_settled', 'land_p1', 'land_b1', 'land_p2', 'land_b2', 'land_third_player', 'land_third_banker',
                          'reveal_p1', 'reveal_p2', 'reveal_b1', 'reveal_b2', 'reveal_third_player', 'reveal_third_banker', 'strike']
            agg = {}
            for au in audio[dev]:
                r = R.get((au.get('session'), au['round']))
                if not r: continue
                for t, st in au['onsets']:
                    if st < 90: continue
                    if r.get('bets_open') is not None and t > r['bets_open']: agg.setdefault(('Bets open', 'sound_after_bets_open', 'bets_open'), []).append(t - r['bets_open']); continue
                    if r.get('lightning_first') is not None and t < r['lightning_first'] - 100: agg.setdefault(('Commit', 'sound_after_commit', 'commit'), []).append(t); continue
                    if r.get('credit') is not None and t > r['credit']: agg.setdefault(('Collection', 'sound_after_credit', 'credit'), []).append(t - r['credit']); continue
                    if r.get('result_banner') is not None and t > r['result_banner'] - 150: agg.setdefault(('Result', 'sound_after_result', 'result_banner'), []).append(t - r['result_banner']); continue
                    best = min(((abs(t - r[x]), x) for x in near_beats if r.get(x) is not None and t - r[x] >= -150), default=None)
                    if best:
                        grp = 'reveal' if best[1].startswith('reveal') else 'land' if best[1].startswith('land') else best[1]
                        agg.setdefault(({'reveal': 'Reveal', 'land': 'Deal'}.get(grp, 'Lightning cards' if grp.startswith('lightning') else 'Lightning strike'), f'sound_after_{grp}', grp), []).append(t - r[best[1]])
            for (cue, beat, anchor), vs in sorted(agg.items()):
                if len(vs) < 3: continue
                st = stats(vs); dd[f'audio/{beat}'] = st
                beats.append({'cue': cue, 'beat': beat, 'branch': 'all', 'anchor': anchor, 'kind': 'audio', 'observed': {k: st[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL['audio'],
                              'note': 'strong spectral-flux onsets (>= 90 MAD), music bus muted, attributed to the phase or nearest preceding visual beat; raw recorded time (about +30-40 ms after the page event)'})
        cad['profiles']['normal'][dev] = dict(summary, beats=beats)
        dist['profiles']['normal'][dev] = dd
    json.dump(cad, open(out_c, 'w'), indent=1)
    json.dump(dist, open(out_d, 'w'), indent=1)
    if rejected_out:
        with open(rejected_out, 'w') as f:
            for x in rejected_all: f.write(json.dumps(x) + '\n')


if __name__ == '__main__':
    main()
