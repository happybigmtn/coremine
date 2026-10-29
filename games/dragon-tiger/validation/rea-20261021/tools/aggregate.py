"""Freeze Dragon Tiger cadence bands from every session's beats.jsonl.

Usage: python aggregate.py OUT_DIR SESSION_DIR... (each session dir's name prefix gives its profile:
desktop-*, portrait-*, landscape-*, small-*; free-hand sessions are analysed with --free).
       python aggregate.py --from-rounds ROUNDS_JSONL OUT_DIR (re-aggregate committed round records
       when the private captures are not on the node: each record is re-anchored by analyse.reanchor).
Writes OUT_DIR/rounds.jsonl (every round), OUT_DIR/distributions.json (n, min, p10, median, p90, max,
mean, sd per beat, split by outcome) and games/dragon-tiger/validation/cadence-bands.json.
"""
import json, sys, os, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from analyse import TOOLS_VERSION, reanchor
TOL = {'dom': 50, 'video': 100, 'audio': 150}
CONFIG = {  # values the shipped bundle states (rngdragont.regular.55b12ce5.js; see dragon-tiger-rea.md)
    'cam_in_duration': 1000, 'cam_out_duration': 800, 'result_hold_bet_hand': 2000, 'result_hold_free_hand': 1000,
    'free_gap_dragon_to_tiger_deal': 500,
}
COMMIT_BEATS = [('hud_out_start', 'dom'), ('hud_out_end', 'dom'), ('roads_out_end', 'dom'), ('tap_dealNow', 'audio'), ('deal_start', 'audio'),
                ('result_tile', 'dom'), ('rebet_label', 'dom'), ('hud_in_end', 'dom')]
DEAL_BEATS = [('slide_dragon', 'audio'), ('flip_dragon', 'audio'), ('slide_tiger', 'audio'), ('flip_tiger', 'audio'), ('cam_in_start', 'video'), ('cam_in_end', 'video'),
              ('voice', 'audio'), ('red_L', 'video'), ('gold_R', 'video'), ('highlight_on', 'video'), ('last_win_title', 'dom'), ('result_tile', 'dom'), ('winner_label', 'dom'), ('post_voice_cue', 'audio'),
              ('balance_update', 'dom'), ('count_increment', 'dom'), ('chipstack', 'audio'), ('win_message_gone', 'dom'), ('result_tile_gone', 'dom'), ('cam_out_start', 'video'),
              ('cam_out_end', 'video'), ('collect_cards', 'audio'), ('cards_in_holder', 'audio'), ('rebet_label', 'dom'), ('roads_in', 'dom'), ('hud_in_start', 'dom'), ('hud_in_end', 'dom')]

def stats(xs):
    xs = np.array([x for x in xs if x is not None], float)
    if not len(xs): return None
    q = lambda p: round(float(np.percentile(xs, p)), 1)
    return {'n': int(len(xs)), 'min': round(float(xs.min()), 1), 'p10': q(10), 'median': q(50), 'p90': q(90), 'max': round(float(xs.max()), 1), 'mean': round(float(xs.mean()), 1), 'sd': round(float(xs.std()), 1)}

def outcome(r):
    t = (r.get('result_text') or '').upper(); v = r.get('voice') or ''
    if t:  # the result tile's own text wins over the voice match
        w = t.split(' ')[0]
        return {'DRAGON': 'dragon', 'TIGER': 'tiger', 'TIE': 'tie'}.get(w, 'suited_tie' if 'SUITED' in t else 'unknown')
    if 'SUITED' in t or 'suitedTie' in v: return 'suited_tie'
    if 'TIE' in t or v == 'voice_tie': return 'tie'
    if 'DRAGON' in t or 'dragon' in v: return 'dragon'
    if 'TIGER' in t or 'tiger' in v: return 'tiger'
    return 'unknown'

def bands(rows):
    """The per-profile band rows and the per-outcome distributions of analysed round records."""
    profiles = {}; dist = {}
    for (prof, free), grp in sorted({(r['profile'], r['free']): None for r in rows}.items()):
        rs = [r for r in rows if r['profile'] == prof and r['free'] == free]
        key = f"{prof}{'-free' if free else ''}"
        val = lambda r, b: r['deal_start'] if b == 'deal_start' else ({**r['dom'], **r['audio'], **r['video']}).get(b)
        beats = []
        for b, kind in COMMIT_BEATS:
            s = stats([val(r, b) for r in rs])
            if s: beats.append({'beat': b, 'anchor': 'commit', 'kind': kind, 'observed': {k: s[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL[kind]})
        for b, kind in DEAL_BEATS:
            s = stats([r.get('from_deal_start', {}).get(b) for r in rs])
            if s: beats.append({'beat': b, 'anchor': 'deal_start', 'kind': kind, 'observed': {k: s[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL[kind]})
        CAM = [('result_tile', 'dom'), ('winner_label', 'dom'), ('last_win_title', 'dom'), ('highlight_on', 'video'), ('balance_update', 'dom'), ('win_message_gone', 'dom'),
               ('cam_in_end', 'video'), ('cam_out_start', 'video'), ('cam_out_end', 'video'), ('rebet_label', 'dom'), ('roads_in', 'dom'), ('hud_in_start', 'dom'), ('hud_in_end', 'dom')]
        for b, kind in CAM:
            s = stats([r.get('from_cam_in_start', {}).get(b) for r in rs])
            if s: beats.append({'beat': b, 'anchor': 'cam_in_start', 'kind': kind, 'observed': {k: s[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': max(TOL[kind], TOL['video'])})
        s = stats([r['video'].get('cam_in_start') for r in rs])
        if s: beats.append({'beat': 'cam_in_start', 'anchor': 'commit', 'kind': 'video', 'observed': {k: s[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL['video']})
        for name, a, z, kind, cfg in [('cam_in_duration_visible', 'cam_in_start', 'cam_in_end', 'video', 'cam_in_duration'), ('cam_out_duration_visible', 'cam_out_start', 'cam_out_end', 'video', 'cam_out_duration'),
                                      ('hud_in_duration', 'hud_in_start', 'hud_in_end', 'dom', None), ('hud_out_duration', 'hud_out_start', 'hud_out_end', 'dom', None),
                                      ('tile_after_tiger_flip', 'flip_tiger', 'result_tile', 'audio', None), ('rebet_after_tile', 'result_tile', 'rebet_label', 'dom', None),
                                      ('dragon_slide_to_flip', 'slide_dragon', 'flip_dragon', 'audio', None), ('tiger_slide_to_flip', 'slide_tiger', 'flip_tiger', 'audio', None),
                                      ('dragon_flip_to_tiger_slide', 'flip_dragon', 'slide_tiger', 'audio', None), ('dragon_slide_to_tiger_slide', 'slide_dragon', 'slide_tiger', 'audio', 'free_gap_dragon_to_tiger_deal' if free else None)]:
            xs = []
            for r in rs:  # both ends share the commit anchor, so a duration needs no deal anchor
                at = {**r['dom'], **r['audio'], **r['video']}; va, vz = at.get(a), at.get(z)
                xs.append(None if va is None or vz is None else round(vz - va, 1))
            s = stats(xs)
            if s:
                e = {'beat': name, 'anchor': 'duration', 'kind': kind, 'observed': {k: s[k] for k in ('n', 'min', 'p10', 'median', 'p90', 'max')}, 'tolerance_ms': TOL[kind]}
                if cfg: e['configured'] = CONFIG[cfg]
                beats.append(e)
        oc = {}
        for r in rs: oc[r['outcome']] = oc.get(r['outcome'], 0) + 1
        profiles[key] = {'rounds': len(rs), 'outcomes': oc, 'sessions': sorted({r['session'] for r in rs}), 'audio_latency_ms': sorted({r['audio_latency_ms'] for r in rs if r['audio_latency_ms'] is not None}), 'beats': beats}
        dist[key] = {o: {b: stats([r.get('from_deal_start', {}).get(b) for r in rs if r['outcome'] == o]) for b, _ in DEAL_BEATS} for o in oc}
    return profiles, dist

def write(out, rows, provenance):
    os.makedirs(out, exist_ok=True)
    with open(f'{out}/rounds.jsonl', 'w') as f:
        for r in rows: f.write(json.dumps(r) + '\n')
    profiles, dist = bands(rows)
    json.dump(dist, open(f'{out}/distributions.json', 'w'), indent=1)
    excluded = [{'session': r['session'], 'round': r['round'], 'reason': r['deal_start_source']} for r in rows if r['deal_start_source'].startswith('excluded')]
    bands_ = {'schema_version': 1, 'tools_version': TOOLS_VERSION, 'provenance': provenance, 'excluded_from_deal_anchor': excluded, 'campaign': 'games-dragon-tiger-rea (2026-10-21)', 'reference_build': 'rngdragont.regular.55b12ce5.js',
             'clock': 'ms. commit = the DEAL input (driver epoch). cam_in_start = the first screencast frame of the camera flight toward the dealing view (the 1 s ease-in-out keeps the first ~0.3-0.5 s under the motion threshold, so it trails deal_start; it is the anchor on phones, where music masks the audio cues). deal_start = first slideCardFromShoe cue minus the session audio chain latency (median tap(dealNow) onset minus DEAL input; the reference plays tap synchronously in the DEAL handler). DOM: page clock of the game frame. Video: CDP screencast frame timestamps. Audio: wall-clock pts of the null-sink capture, corrected by the chain latency.',
             'playback_rates': 'The reference offers one Playback Rate for bet hands (Deal speed ratio 1; Settings has no game-speed control, SpeedMode is overridden off). Free hands (no bet) run the deal at speed ratio 2. Profiles keyed <device>[-free].',
             'tolerance_ms': TOL, 'check': 'an EDGE beat passes when it falls inside [min - tol, max + tol] of its row, measured from the same anchor',
             'configured': CONFIG, 'profiles': profiles}
    json.dump(bands_, open(os.path.join(os.path.dirname(__file__), '..', '..', 'cadence-bands.json'), 'w'), indent=1)
    print({k: (v['rounds'], v['outcomes']) for k, v in profiles.items()})

def main(out, dirs):
    rows = []
    for d in dirs:
        for l in open(f'{d}/beats.jsonl'):
            r = json.loads(l); r['profile'] = os.path.basename(d.rstrip('/')).split('-')[0]; r['outcome'] = outcome(r); rows.append(r)
    write(out, rows, 'analysed from the private captures (analyse.py per session, then aggregate.py)')

def from_rounds(path, out):
    rows = [reanchor(json.loads(l)) for l in open(path)]
    for r in rows: r['outcome'] = outcome(r)
    write(out, rows, f're-aggregated by aggregate.py --from-rounds from the committed per-round records ({os.path.basename(path)}), each re-anchored by analyse.reanchor; the private captures were not on the node')

if __name__ == '__main__':
    if sys.argv[1] == '--from-rounds': from_rounds(sys.argv[2], sys.argv[3])
    else: main(sys.argv[1], sys.argv[2:])
