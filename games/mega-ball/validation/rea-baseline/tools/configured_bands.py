#!/usr/bin/env python3
"""configured_bands.py [OUT_DIR] -- the frozen Mega Ball bands from configuration (standard library only).

Used when no timed capture is available on the node (2026-10-21: the public demo answers "free play demo
mode is not available in your jurisdiction", raw/launch-desktop/probe-desktop.json). Every row says where
its number comes from:

  configured  a literal value in bundle-facts.json, named by `fact` (a path into that file);
  derived     arithmetic over configured values, `formula` gives the terms; lo/hi when the bundle leaves
              open whether two timers run one after the other or together;
  reported    a figure the first campaign (another node, 2026-10-21) wrote into the research document;
              `quote` is the exact text, check_cadence.py finds its line. The rounds behind it were not
              committed and cannot be re-checked from this repository;
  unmeasured  no configured value and no reported figure; the row says what a capture must measure.

Writes OUT_DIR/cadence-bands.json, distributions.json (no measured distributions), rounds.jsonl (one
configured reference timeline per Playback Rate, `measured: false`) and layout.json. tools/aggregate.py
replaces cadence-bands.json, distributions.json and rounds.jsonl when a campaign is captured.
"""
import json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = os.path.join(HERE, '..')
OUT = sys.argv[1] if len(sys.argv) > 1 else BASE
F = json.load(open(os.path.join(BASE, 'bundle-facts.json')))
DOC = 'research/games-local/mega-ball-rea.md'
TOL = {'dom': 50, 'ws': 50, 'video': 100, 'audio': 150}
SPEEDS = ('fast', 'normal', 'slow')


def fact(path):
    cur = F
    for part in path.replace(']', '').replace('[', '.').split('.'):
        cur = cur[int(part)] if isinstance(cur, list) else cur[part]
    return cur


def configured(cue, beat, anchor, kind, path, note=None, scale=1):
    v = fact(path)
    r = {'cue': cue, 'beat': beat, 'anchor': anchor, 'kind': kind, 'source': 'configured', 'fact': path,
         'configured_ms': round(v * scale) if isinstance(v, (int, float)) else None, 'tolerance_ms': TOL[kind], 'observed': None}
    if scale != 1:
        r['fact_scale'] = scale
    if note:
        r['note'] = note
    return r


def derived(cue, beat, anchor, kind, lo_terms, hi_terms=None, note=None):
    """terms: list of fact paths or integer constants (ms) summed; hi_terms when concurrency is open."""
    val = lambda ts: sum(t if isinstance(t, (int, float)) else fact(t) for t in ts)
    r = {'cue': cue, 'beat': beat, 'anchor': anchor, 'kind': kind, 'source': 'derived',
         'formula': {'lo': lo_terms, 'hi': hi_terms or lo_terms},
         'derived_ms': {'lo': val(lo_terms), 'hi': val(hi_terms or lo_terms)}, 'tolerance_ms': TOL[kind], 'observed': None}
    if note:
        r['note'] = note
    return r


def reported(row, quote, value_ms, precision_ms):
    """attach a first-campaign prose figure (value_ms a number or [lo, hi]) to a row."""
    row['reported'] = {'source_doc': DOC, 'quote': quote, 'value_ms': value_ms, 'precision_ms': precision_ms,
                       'campaign': 'first campaign, 2026-10-21, another node; rounds not committed'}
    return row


def unmeasured(cue, beat, anchor, kind, note):
    return {'cue': cue, 'beat': beat, 'anchor': anchor, 'kind': kind, 'source': 'unmeasured', 'tolerance_ms': TOL[kind],
            'observed': None, 'note': note}


def beats(sp):
    d = f'ball_draw_delays.{sp}_ms'
    rows = []
    rows.append(reported(unmeasured('Play', 'ws_game_result', 'play', 'ws',
                'StartGame is sent on the PLAY press and one GameResult carries the whole round; network latency, not a client timer'),
                'about 0.4–0.8 s', [400, 800], 50))
    rows.append(unmeasured('Bets closed', 'panel_hidden', 'play', 'dom',
                           'the bet panel hides after PLAY; no configured delay among the bundle facts'))
    if sp == 'fast':
        rows.append({'cue': 'Camera draw', 'beat': 'camera_draw_duration', 'anchor': 'BallDrawing phase', 'kind': 'video', 'source': 'not_applicable',
                     'fact': 'camera.desktop_and_landscape.fast_pose.used_when', 'tolerance_ms': TOL['video'], 'observed': None,
                     'note': 'no camera move in Fast: the Fast betting pose is also the drawing and multiplier pose (timing_table.ballDrawingPosition.fast = 2000 is not used for a move)'})
    else:
        rows.append(configured('Camera draw', 'camera_draw_duration', 'BallDrawing phase', 'video', f'timing_table.ballDrawingPosition.{sp}',
                               'push-in to the track, ease-out; runs while the balls are drawn'))
    rows.append(unmeasured('First ball', 'ball_1', 'play', 'dom',
                           'first HUD ball after PLAY: GameResult latency plus the BallDrawing phase start; no configured offset among the bundle facts'))
    first = configured('Ball cadence', 'interval_balls_2_to_16', 'previous ball', 'dom', f'{d}[0]',
                       'one interval per ball 2..16 (delay after balls 1..15); BallTick sound 400 ms after each ball starts its draw')
    if sp == 'normal':
        reported(first, 'about 0.31 s between balls 2–16 at Normal', 310, 5)
    rows.append(first)
    for k in (17, 18, 19, 20):
        rows.append(configured('Ball cadence', f'interval_ball_{k}', f'ball_{k-1}', 'dom', f'{d}[{k-2}]'))
    rows.append(derived('Last ball', 'ball_1_to_ball_20', 'ball_1', 'dom', [f'{d}[{i}]' for i in range(19)],
                        note='sum of the 19 delays after balls 1..19'))
    rows.append(configured('Mega Ball time', 'powerball_phase_after_last_ball', 'ball_20', 'dom', f'{d}[19]',
                           'delay after ball 20 before the PowerBallDrawing phase (reel launch, WheelLaunch sound)'))
    if sp != 'fast':
        rows.append(configured('Camera mega_multiplier', 'camera_mega_multiplier_duration', 'PowerBallDrawing phase', 'video',
                               f'timing_table.powerMultiplierPosition.{sp}', 'pull back to show the reel and colour wall, ease in-out; concurrent with the reel spin'))
    else:
        rows.append({'cue': 'Camera mega_multiplier', 'beat': 'camera_mega_multiplier_duration', 'anchor': 'PowerBallDrawing phase', 'kind': 'video',
                     'source': 'not_applicable', 'fact': 'camera.desktop_and_landscape.fast_pose.used_when', 'tolerance_ms': TOL['video'],
                     'observed': None, 'note': 'no camera move in Fast (already in the Fast pose); timing_table.powerMultiplierPosition.fast = 1000 is not used for a move'})
    rows.append(configured('Mega multiplier lands', 'reel_spin', 'PowerBallDrawing phase', 'video', 'mega_multiplier_reel.spin.duration_s',
                           'the fact is in seconds: the reel spins 3.0 s with keys at 1.75 s, 2.5 s (overshoot), 2.75 s and 3.0 s; then the colour wall blends over 0.3 s', scale=1000))
    cam = [] if sp == 'fast' else [f'timing_table.powerMultiplierPosition.{sp}']
    land = derived('Mega multiplier lands', 'counter_start_after_last_ball', 'ball_20', 'dom', [f'{d}[19]', 3000], [f'{d}[19]'] + cam + [3000],
                   note='HUD counter starts when the reel lands; lo = camera move and 3 s spin together, hi = one after the other')
    if sp == 'normal':
        reported(land, 'about 5.7 s from the 20th ball to the multiplier landing', 5700, 50)
    rows.append(land)
    run = derived('Mega Ball drawn', 'counter_run', 'counter start', 'dom', ['timing_table.powerBallPosition.' + sp, 400],
                  note='camera to the Mega Ball pose (2.5 s), FinalBallShown, +400 ms the HUD shows the number; assumes the camera move starts at the landing')
    rows.append(run)
    num = derived('Mega Ball drawn', 'mega_number_after_last_ball', 'ball_20', 'dom',
                  land['formula']['lo'] + run['formula']['lo'], land['formula']['hi'] + run['formula']['lo'])
    if sp == 'normal':
        reported(num, 'about 8.7 s to the Mega Ball number', 8700, 50)
    rows.append(num)
    second = derived('Second Mega Ball', 'second_counter_after_first_number', 'first mega number', 'dom', [1500, 500, 3000],
                     note='double Mega Ball rounds only: the 1500 + 500 ms hold after the HUD number, then a second 3 s reel spin (SecondPowerBall sound)')
    if sp == 'fast':
        reported(second, '≈5.2 s after the first number', 5200, 50)
        second['reported']['note'] = 'from the double Mega Ball rounds (desktop Fast and portrait); the hold and spin carry no rate dimension'
        second['gap'] = {'ms': 200, 'note': 'the reported figure is about 200 ms above the configured hold plus spin; the same margin separates the reported 5.7 s Normal landing from its 5.5 s concurrent lower bound. The first campaign ran under heavy load, which stretches the per-frame scene timers (section 10); a capture must settle whether a fixed beat of about 200 ms precedes the HUD counter'}
    rows.append(second)
    rows.append(derived('Second Mega Ball', 'second_number_after_first_number', 'first mega number', 'dom',
                        [1500, 500, 3000, 'timing_table.powerBallPosition.' + sp, 400], note='double Mega Ball rounds only'))
    rows.append(derived('Result', 'result_tile_in_after_mega_number', 'last mega number', 'dom', [1500, 500],
                        note='hold after the HUD Mega Ball number (round_choreography.PowerBallDrawing_ball), then GameResolved: win/no-win stinger, result tile'))
    rows.append(reported(unmeasured('Result', 'result_tile_fade_in', 'result tile in', 'dom', 'opacity 0 to 1 of the result tile; no configured value among the bundle facts'),
                         'about 0.3–0.4 s', [300, 400], 50))
    rows.append(configured('Camera resolve', 'camera_resolve_duration', 'GameResolved', 'video', f'timing_table.gameResolvedPosition.{sp}',
                           'back to the betting pose (Fast: the Fast pose) while the balls run down the return paths'))
    rows.append(configured('Bets open', 'bets_reopen_after_result', 'result tile in', 'dom', 'settings_defaults.rngGameResultDisplayDuration_ms',
                           'result display duration (bundle default, not overridden by the served config); the tile, cards and LAST WIN hold this long'))
    rows.append(configured('Bets open', 'camera_bets_opened', 'BetsOpened', 'video', 'camera.desktop_and_landscape.bets_opened',
                           'text fact: 1 s ease to the betting pose; Normal and Relax then start the 8 s tease and 6.4 s sway'))
    rows[-1]['configured_ms'] = 1000
    rows.append(derived('Round', 'ball_1_to_bets_open', 'ball_1', 'dom',
                        [f'{d}[{i}]' for i in range(19)] + num['formula']['lo'] + [1500, 500, 'settings_defaults.rngGameResultDisplayDuration_ms'],
                        [f'{d}[{i}]' for i in range(19)] + num['formula']['hi'] + [1500, 500, 'settings_defaults.rngGameResultDisplayDuration_ms'],
                        note='one Mega Ball; a second adds second_number_after_first_number; the full PLAY-to-bets-open cycle adds PLAY to ball_1 (unmeasured, at least the GameResult latency)'))
    return rows


def audio(sp):
    d = F['ball_draw_delays']
    return [
        {'cue': 'FpPlaySound', 'fires': 'on the PLAY press', 'anchor': 'play', 'offset_ms': 0, 'source': 'configured', 'fact': 'interaction.play_sound'},
        {'cue': 'Bundle1/10/15/25CardSound', 'fires': 'on a bundle bought, by bundle size class', 'anchor': 'buy press', 'offset_ms': 0, 'source': 'configured', 'fact': 'sound.cues'},
        {'cue': 'UndoSound, IncreaseBetSound, DecreaseBetSound', 'fires': 'on UNDO and card value -/+', 'anchor': 'press', 'offset_ms': 0, 'source': 'configured', 'fact': 'sound.cues'},
        {'cue': 'clickingFail', 'fires': 'refused press, debounced 300 ms, with the 1800 ms refusal tooltip', 'anchor': 'press', 'offset_ms': 0, 'source': 'configured', 'fact': 'interaction.bundle_refusal'},
        {'cue': 'BallsDrawingBgmSound', 'fires': 'music bed from the BallDrawing phase (loops, gain 0.7, 1 s fade when stopped)', 'anchor': 'BallDrawing phase', 'offset_ms': 0, 'source': 'configured', 'fact': 'round_choreography.BallDrawing'},
        {'cue': 'BallDrawnSound (BallTick)', 'fires': 'once per numbered ball, 20 per round', 'anchor': 'each ball draw start', 'offset_ms': d['ball_drawn_sound_after_ms'],
         'spacing_ms': d[f'{sp}_ms'][:19], 'source': 'configured', 'fact': 'ball_draw_delays.ball_drawn_sound_after_ms',
         'note': 'the BallTick sample is about 0.30 s, longer than the 200 ms Fast spacing, so Fast ticks overlap' if sp == 'fast' else None},
        {'cue': 'CardsSortingSound', 'fires': 'when the card order changes during the draw (only once money balls exist)', 'anchor': 'ball', 'offset_ms': None, 'source': 'configured', 'fact': 'interaction.card_sort_sound'},
        {'cue': 'FirstLineHitSound / LinesHitSound', 'fires': 'when the total completed-line count rises: the first line, then any further', 'anchor': 'ball', 'offset_ms': None, 'source': 'configured', 'fact': 'interaction.line_hit_sound'},
        {'cue': 'MultiplierBgmSound + WheelLaunchSound', 'fires': 'PowerBallDrawing phase: the reel launches (second Mega Ball: SecondPowerBallSound instead)', 'anchor': 'ball_20',
         'offset_ms': d[f'{sp}_ms'][19], 'source': 'derived', 'fact': f'ball_draw_delays.{sp}_ms[19]', 'note': 'WheelLaunch (sample about 10.7 s) fades out over 1 s on landing'},
        {'cue': 'MultiplierLandHighValueSound / MultiplierLandLowValueSound', 'fires': 'reel lands: above 15x High, otherwise Low', 'anchor': 'reel launch', 'offset_ms': 3000, 'source': 'configured', 'fact': 'mega_multiplier_reel.spin.duration_s'},
        {'cue': 'FinalBallShownSound', 'fires': 'the Mega Ball is drawn; the HUD shows its number 400 ms later', 'anchor': 'HUD Mega Ball number', 'offset_ms': -400, 'source': 'configured', 'fact': 'round_choreography.PowerBallDrawing_ball'},
        {'cue': 'GameResolvedBgmSound + WinSmall/WinMedium/WinBig/NoWin', 'fires': 'GameResolved: net win under 100% of the stake Small, exactly 100% Medium, over 100% Big, no win NoWin', 'anchor': 'last HUD Mega Ball number',
         'offset_ms': 2000, 'source': 'derived', 'fact': 'round_choreography.PowerBallDrawing_ball', 'note': 'the 1500 + 500 ms hold'},
        {'cue': 'BetsOpenedBgmSound', 'fires': 'BetsOpened; the four stingers stop', 'anchor': 'result tile in', 'offset_ms': F['settings_defaults']['rngGameResultDisplayDuration_ms'], 'source': 'derived', 'fact': 'settings_defaults.rngGameResultDisplayDuration_ms'},
    ]


def timeline(sp):
    """one configured reference round (one Mega Ball), times in ms after ball 1, lo variant (concurrent timers)."""
    dl = F['ball_draw_delays'][f'{sp}_ms']
    t, ev = 0, []
    for k in range(1, 21):
        ev.append([t, f'ball_{k}']); ev.append([t + F['ball_draw_delays']['ball_drawn_sound_after_ms'], f'BallTick_{k}'])
        t += dl[k - 1]
    ev.append([t, 'PowerBallDrawing: reel launch, WheelLaunch']); t += 3000
    ev.append([t, 'reel lands: MultiplierLand, HUD counter starts, colour wall blends 300 ms']); t += F['timing_table']['powerBallPosition'][sp]
    ev.append([t, 'FinalBallShown']); t += 400
    ev.append([t, 'HUD Mega Ball number']); t += 2000
    ev.append([t, 'GameResolved: stinger, result tile']); t += F['settings_defaults']['rngGameResultDisplayDuration_ms']
    ev.append([t, 'BetsOpened'])
    return {'measured': False, 'source': 'configured timeline (bundle-facts.json), not a captured round', 'speed': sp,
            'label': F['speed_modes']['labels'][sp], 'anchor': 'ball_1', 'variant': 'lo: camera moves concurrent with the reel and the draw; one Mega Ball',
            'events_ms': sorted(ev, key=lambda x: x[0])}


bands = {
    'schema_version': 2,
    'campaign': 'games-mega-ball-rea (2026-10-21)',
    'reference': 'Evolution First Person Mega Ball public demo, game bundle ' + F['bundle']['file'],
    'status': 'specified from configuration; no round was timed on this node',
    'capture_attempt': {'when': '2026-10-21T21:51Z', 'node': 'GPU-less fleet node, headless Chromium 156 (SwiftShader)', 'result':
                        'the product page shows "Please note that free play demo mode is not available in your jurisdiction." and offers only a promotional video; no game frame loads',
                        'evidence': ['raw/launch-desktop/probe-desktop.json', 'raw/launch-desktop/ready-desktop.png', 'raw/launch-desktop/launch.log']},
    'sources': {'configured': 'literal value in bundle-facts.json at `fact`', 'derived': 'sum of `formula` terms (fact paths or ms constants); lo/hi bound open concurrency',
                'reported': 'figure in the research document (`quote`) from the first campaign, whose rounds were not committed',
                'unmeasured': 'no value; a capture must measure it', 'not_applicable': 'the beat does not exist at this rate'},
    'clock': 'ms; anchors as named per row (play = the PLAY press; ball_k = the HUD ball list showing k balls; phases as bundle-facts.json round_choreography)',
    'tolerance_ms': TOL,
    'check': 'an EDGE beat passes when it falls in [lo - tol, hi + tol] of its derived row or [configured - tol, configured + tol] of its configured row; reported figures are cross-checked against the derived bands by tools/check_cadence.py',
    'device_note': 'the bundle timers carry no device dimension: the same rows hold at 1440x900, 1024x768, 390x844 and 844x390; only camera poses differ (bundle-facts.json camera)',
    'betting_window': 'none: no betting timer is among the bundle facts; betting stays open until the player presses PLAY (the first campaign driver bought and played at its own pace, tools/rounds.mjs)',
    'profiles': {sp: {'label': F['speed_modes']['labels'][sp], 'rounds_measured': 0, 'beats': beats(sp)} for sp in SPEEDS},
    'audio_cues': {sp: [{k: v for k, v in c.items() if v is not None} for c in audio(sp)] for sp in SPEEDS},
}
json.dump(bands, open(os.path.join(OUT, 'cadence-bands.json'), 'w'), indent=1, ensure_ascii=False)

json.dump({'schema_version': 2, 'status': 'no measured distributions: no round was timed on this node (cadence-bands.json capture_attempt)',
           'profiles': {f'{sp}/desktop': {} for sp in SPEEDS},
           'refill': 'tools/aggregate.py RAW_DIR . writes full distributions (n, min, p10, median, p90, max, mean, sd) per beat from a timed campaign'},
          open(os.path.join(OUT, 'distributions.json'), 'w'), indent=1)

with open(os.path.join(OUT, 'rounds.jsonl'), 'w') as f:
    for sp in SPEEDS:
        f.write(json.dumps(timeline(sp)) + '\n')

layout = {
    'schema_version': 2,
    'status': 'no DOM dump on this node (demo refused for jurisdiction); figures below are the first campaign\'s as written in the research document, and bundle configuration',
    'viewports': {
        '1440x900': {'game_frame': {'w': 1440, 'h': 855}, 'canvas': {'w': 1440, 'h': 810, 'share_h_of_frame': round(810 / 855, 3)},
                     'result_tile': {'w': 331, 'h': 108, 'share_w': round(331 / 1440, 3), 'share_h': round(108 / 900, 3)},
                     'source': 'reported', 'quotes': ['1440×810 inside the 1440×855 game frame at 1440×900', '331×108 px at 1440×900']},
        '1024x768': {'source': 'unmeasured'},
        '390x844': {'source': 'unmeasured', 'configured': 'camera viewport 1.5x the canvas height (bundle-facts.json camera.phone_portrait.viewport); speed under Menu > Settings > Game speed'},
        '844x390': {'source': 'unmeasured', 'configured': 'phone landscape betting pose target (0, 125, 10), beta 77 (camera.desktop_and_landscape.betting_default_phone_landscape)'},
    },
    'configured': {'enhanced_card_layout_above_cards': F['served_config']['switch_enhanced_card_layout_limit'], 'max_cards': F['served_config']['max_cards_count'],
                   'ball_colours_default': F['settings_defaults']['ball_colors_default'][:3], 'refusal_tooltip_ms': 1800},
    'hud_named_in_document': ['HUD ball list (two rows of ten, header Balls left / Mega Ball / Recent Multipliers)', 'expected-balls strip above the cards', 'cards (re-sorted, best first and largest)', 'TOTAL WIN under the cards', 'result tile centred over the drum', 'bottom-left TOTAL BET / LAST WIN pill', 'bundles 1/10/25/100, UNDO, card value -/+, PLAY/REPEAT', 'speed menu bottom right (desktop)'],
    'roles': 'data-role names that a capture should dump: tools/layout_summary.py KEY',
}
json.dump(layout, open(os.path.join(OUT, 'layout.json'), 'w'), indent=1, ensure_ascii=False)
print('wrote', OUT)
