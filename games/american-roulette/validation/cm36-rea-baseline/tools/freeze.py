"""CM-36 frozen cadence tables. Reads analysis/distributions.json and writes cadence.json: for every
Playback-Rate profile (reference Normal and Fast) and device, each beat's observed range (n, min, p10,
median, p90, max) with its anchor, branch, configured value where the shipped bundle states one, and
the check tolerance EDGE's timing tests add on both sides of [min, max].
Usage: freeze.py distributions.json cadence.json"""
import json
import sys

D = json.load(open(sys.argv[1]))
TOL = {'dom': 50, 'video': 100, 'audio': 150, 'wheel': 150}

# configured values from the shipped game bundle rngroulett.horizon.preview.0531f6f3.js module 14755
# (desktop camera table H/L via $U, phone camera table i/O via b9, speed tables T/$ and _/N)
CONFIG = {
    ('desktop', 'normal'): {'cam_to_wheel_duration': 1800, 'cam_to_grid_duration': 1000, 'rebet_hold': 4000,
                            'winning_animation': 4000, 'losing_chips_fade_delay': 3000, 'flying_chips_delay': 400,
                            'initial_spin_min_max': [7000, 8000]},
    ('desktop', 'fast'): {'cam_to_wheel_duration': 1800, 'cam_to_wheel_quick_spin_duration': 1000, 'cam_to_grid_duration': 500,
                          'rebet_hold': 3000, 'winning_animation': 700, 'losing_chips_fade_delay': 2000,
                          'flying_chips_delay': 200, 'initial_spin_min_max': [500, 600]},
    ('portrait', 'normal'): {'cam_to_wheel_duration': 1500, 'zoom_at_result_duration': 500, 'leave_wheel_win_duration': 1500,
                             'leave_wheel_loss_duration': 800, 'final_return_duration': 800, 'rebet_hold': 4000,
                             'initial_spin_min_max': [7000, 8000]},
    ('portrait', 'fast'): {'cam_to_wheel_duration': 1000, 'zoom_at_result_duration': 500, 'leave_wheel_win_duration': 1000,
                           'leave_wheel_loss_duration': 800, 'final_return_duration': 800, 'rebet_hold': 3000,
                           'initial_spin_min_max': [500, 600]},
}
CONFIG[('landscape', 'normal')] = CONFIG[('portrait', 'normal')]
CONFIG[('landscape', 'fast')] = CONFIG[('portrait', 'fast')]
CONFIG[('small', 'normal')] = CONFIG[('desktop', 'normal')]
CONFIG[('small', 'fast')] = CONFIG[('desktop', 'fast')]

# (cue, beat id, source table, key, branch, kind, anchor)
BEATS = [
    ('Commit', 'commit', None, None, 'all', 'dom', 'commit'),
    ('Camera to wheel', 'cam_to_wheel_start', 'from_commit', 'cam_to_wheel_start', 'all', 'video', 'commit'),
    ('Camera to wheel', 'cam_to_wheel_end', 'from_commit', 'cam_to_wheel_end', 'all', 'video', 'commit'),
    ('Camera to wheel', 'cam_to_wheel_duration', 'derived_all', 'cam_to_wheel_duration', 'all', 'video', 'duration'),
    ('Launch', 'ball_roll_sound_start', 'audio', 'roll_start@music_off', 'all', 'audio', 'commit'),
    ('Launch', 'ui_click_sound', 'audio', 'ui_click@music_off', 'all', 'audio', 'commit'),
    ('Pre-roll', 'first_impact_sound', 'audio', 'impact_first@music_off', 'all', 'audio', 'commit'),  # Normal only (see below)
    ('Pre-roll', 'ball_first_seen_on_track', 'wheel', 'ball_first_seen', 'all', 'wheel', 'commit'),
    ('Pre-roll', 'ball_leaves_track', 'wheel', 'ball_leave_track', 'all', 'wheel', 'commit'),
    ('Landing', 'ball_settled_in_pocket', 'wheel', 'ball_settled', 'all', 'wheel', 'commit'),
    ('Landing', 'ball_settled_to_result', 'derived_all', 'ball_settled_to_result', 'all', 'wheel', 'duration'),
    ('Landing', 'last_impact_sound_to_result', 'audio', 'impact_last_to_result@music_off', 'all', 'audio', 'duration'),
    ('Result', 'result', 'from_commit', 'result_banner', 'all', 'dom', 'commit'),
    ('Result', 'tile_in_start', 'derived_all', 'result+tile_in_start', 'all', 'dom', 'result'),
    ('Result', 'tile_in_duration', 'derived_all', 'tile_in_duration', 'all', 'dom', 'duration'),
    ('Result', 'zoom_at_result_start', 'derived_all', 'zoom_at_result_start_after_result', 'all', 'video', 'result'),
    ('Result', 'zoom_at_result_duration', 'derived_all', 'zoom_at_result_duration', 'all', 'video', 'duration'),
    ('Credit', 'credit', 'derived_win', 'result+credit', 'win', 'dom', 'result'),
    ('Credit', 'win_amount_in', 'derived_win', 'result+win_amount_in_start', 'win', 'dom', 'result'),
    ('Collection', 'losing_chip_fade_start', 'derived_all', 'losing_chip_fade_start_after_result', 'all', 'video', 'result'),
    ('Collection', 'losing_chip_fade_end', 'derived_all', 'losing_chip_fade_end_after_result', 'all', 'video', 'result'),
    ('Collection', 'winning_chips_removed', 'derived_win', 'winning_chip_removed_after_result', 'win', 'video', 'result'),
    ('Collection', 'win_chip_sound', 'audio', 'win_chip_sound_after_result@music_off', 'win', 'audio', 'result'),
    ('Rebet window', 'rebet_pills_in_start', 'derived_all', 'result+rebet_in_start', 'all', 'dom', 'result'),
    ('Rebet window', 'rebet_pills_in_duration', 'derived_all', 'rebet_in_duration', 'all', 'dom', 'duration'),
    ('Rebet window', 'rebet_pills_hold', 'derived_all', 'rebet_hold', 'all', 'dom', 'duration'),
    ('Rebet window', 'rebet_pills_out_start', 'derived_all', 'result+rebet_out_start', 'all', 'dom', 'result'),
    ('Rebet window', 'rebet_pills_out_end', 'derived_all', 'result+rebet_out_end', 'all', 'dom', 'result'),
    ('Camera to grid', 'leave_wheel_start_win', 'derived_win', 'leave_wheel_start_after_result', 'win', 'video', 'result'),
    ('Camera to grid', 'leave_wheel_duration_win', 'derived_win', 'leave_wheel_duration', 'win', 'video', 'duration'),
    ('Camera to grid', 'leave_wheel_start_loss', 'derived_loss', 'leave_wheel_start_after_result', 'loss', 'video', 'result'),
    ('Camera to grid', 'leave_wheel_duration_loss', 'derived_loss', 'leave_wheel_duration', 'loss', 'video', 'duration'),
    ('Camera to grid', 'final_return_start_win', 'derived_win', 'final_return_start_after_result', 'win', 'video', 'result'),
    ('Camera to grid', 'final_return_duration_win', 'derived_win', 'final_return_duration', 'win', 'video', 'duration'),
    ('Bets open', 'tile_out_start_win', 'derived_win', 'result+tile_out_start', 'win', 'dom', 'result'),
    ('Bets open', 'tile_out_start_loss', 'derived_loss', 'result+tile_out_start', 'loss', 'dom', 'result'),
    ('Bets open', 'tile_out_duration', 'derived_all', 'tile_out_duration', 'all', 'dom', 'duration'),
    ('Bets open', 'bets_open_win', 'derived_win', 'result+banner_gone', 'win', 'dom', 'result'),
    ('Bets open', 'bets_open_loss', 'derived_loss', 'result+banner_gone', 'loss', 'dom', 'result'),
    ('Bets open', 'cycle_win', 'from_commit_win', 'banner_gone', 'win', 'dom', 'commit'),
    ('Bets open', 'cycle_loss', 'from_commit_loss', 'banner_gone', 'loss', 'dom', 'commit'),
    ('Bets open', 'rebet_button_sound_after_bets_open', 'audio', 'button_sound_after_bets_open@music_off', 'all', 'audio', 'bets_open'),
]
KEEP = ('n', 'min', 'p10', 'median', 'p90', 'max')
DEVICES = {'desktop': 'desktop 1440x900 (headless GPU, 60 fps screencast)', 'portrait': 'phone portrait 390x844 DPR 3',
           'landscape': 'phone landscape 844x390 DPR 3', 'small': 'desktop 1024x768',
           'headful': 'desktop 1440x900 headful with audio sink (audio cues; video at ~30 fps)'}

out = {'schema_version': 1, 'campaign': 'CM-36', 'clock': 'ms; anchor commit = the SPIN input, result = the result tile '
       'appearing (DOM), bets_open = the result tile removed (DOM); page clock (epoch) for DOM, compositor frame time '
       'for video, capture packet wall clock for audio (a sound started on the frame of a DOM change is recorded about 40 ms after it)',
       'tolerance_ms': TOL, 'check': 'a timing test passes when an EDGE beat falls inside [min - tol, max + tol] of its row',
       'profiles': {}}
for speed in ('normal', 'fast'):
    prof = {}
    for dev in ('desktop', 'portrait', 'landscape', 'small'):
        g = D.get(f'{dev}/{speed}')
        if not g:
            continue
        rows = []
        for cue, bid, table, key, branch, kind, anchor in BEATS:
            if bid == 'first_impact_sound' and speed == 'fast':
                continue   # in Fast the first strong onset falls on the track roll as often as on the descent
            src = g
            if table == 'audio':
                # desktop audio comes from the headful sessions (same layout), phones from their own capture
                src = D.get(f'headful/{speed}', {}) if dev == 'desktop' else g
                st = (src.get('audio') or {}).get(key)
            elif table == 'wheel':
                st = (g.get('wheel') or {}).get(key)
            elif table is None:
                st = {'n': g['rounds'], 'min': 0, 'p10': 0, 'median': 0, 'p90': 0, 'max': 0}
            else:
                st = (g.get(table) or {}).get(key)
            if not st or not isinstance(st, dict) or not st.get('n'):
                continue
            row = {'cue': cue, 'beat': bid, 'branch': branch, 'anchor': anchor, 'kind': kind,
                   'observed': {k: st[k] for k in KEEP}, 'tolerance_ms': TOL[kind]}
            cfg = CONFIG.get((dev, speed), {})
            ck = {'cam_to_wheel_duration': 'cam_to_wheel_duration', 'zoom_at_result_duration': 'zoom_at_result_duration',
                  'rebet_pills_hold': 'rebet_hold', 'leave_wheel_duration_win': 'leave_wheel_win_duration' if dev in ('portrait', 'landscape') else 'cam_to_grid_duration',
                  'leave_wheel_duration_loss': 'leave_wheel_loss_duration' if dev in ('portrait', 'landscape') else 'cam_to_grid_duration',
                  'final_return_duration_win': 'final_return_duration', 'losing_chip_fade_start': 'losing_chips_fade_delay',
                  'winning_chips_removed': 'winning_animation', 'ball_leaves_track': 'initial_spin_min_max'}.get(bid)
            if ck and ck in cfg:
                row['configured'] = cfg[ck]
            if table == 'audio':
                row['source'] = 'headful music-off sessions' if dev == 'desktop' else 'music-off sessions of this device'
            rows.append(row)
        prof[dev] = {'device': DEVICES[dev], 'rounds': g['rounds'], 'outcomes': g['outcomes'], 'sessions': g['sessions'], 'beats': rows}
        if g.get('wheel'):
            w = g['wheel']
            prof[dev]['motion'] = {k: ({kk: w[k][kk] for kk in KEEP} if isinstance(w.get(k), dict) and 'n' in w[k] else w.get(k))
                                   for k in w if w.get(k) not in (None, [], {})}
    out['profiles'][speed] = prof
json.dump(out, open(sys.argv[2], 'w'), indent=1)
print({s: {d: len(v['beats']) for d, v in p.items()} for s, p in out['profiles'].items()})
