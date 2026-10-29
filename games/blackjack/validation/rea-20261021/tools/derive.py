#!/usr/bin/env python3
"""derive.py PROJECTION_JSON OUTDIR -- write cadence-bands.json, camera-targets.json, layout.json, sound-cues.json and
interaction-grammar.json for First Person Blackjack from the reference client's code constants (recorded below with
their byte offsets in rngblackja.horizon.24fe2bb4.js, SHA-256 e3dbcbc6...) and from project.py's projection of the
reference table geometry. Nothing here is a live timing measurement: the live demo is geo-blocked from the capture
node (see research/games-local/blackjack-rea.md). Read-only on its inputs."""
import json, math, sys
proj = json.load(open(sys.argv[1])); out = sys.argv[2]
BUNDLE = {'file': 'rngblackja.horizon.24fe2bb4.js', 'sha256': 'e3dbcbc63c110b6f003e9ff01c1f1586b55fe6a5fbb0e9d4449c7b4fe34a3819',
          'origin': 'https://static.egcdn.com/frontend/evo/r2/js/', 'matches_capture': 'BJ-NORMAL-001 (2026-10-12) loaded this exact client',
          'commons': {'commons.rng.bafa111f.js': '6a7c0e2a7d50...', 'commons.10c9b41f.js': '6de9ab8cb708...'}}
MODEL = {'file': 'models/desktop.bj.bc7ee027.babylon', 'origin': 'https://static.egcdn.com/frontend/evo/r2/', 'note': 'anchor nodes identical in bj.c4156a25, bjtable.192cdece, tablebj.*, desktop.bjtable.6836dfaf (checked)'}
W = proj['world_m']
def d3(a, b): return math.dist(a, b)
# Card shoe (BJ-19 C6): the retained client places it in setupShoeTask (offset 757623): cardshoe at (0.6, 0.933, 0.335),
# yaw -0.2 rad, scale 0.87; cardshoe_inside at local (-0.173, 0.046, 0), scale (0.975, 0.93, 0.93); card_ontable_position
# (where a dealt card leaves the shoe) at local (-0.065, -0.038, 0). In desktop.cardshoe.2ff10ce4.babylon card_ontable_position
# is a child of cardshoe_inside, itself a child of cardshoe; all local rotations are zero except the shoe's yaw.
SHOE_TX = {'cardshoe': {'position': [0.6, 0.933, 0.335], 'yaw_rad': -0.2, 'scale': [0.87, 0.87, 0.87]},
           'cardshoe_inside': {'position': [-0.173, 0.046, 0.0], 'scale': [0.975, 0.93, 0.93]},
           'card_ontable_position': {'position': [-0.065, -0.038, 0.0]}}
def shoe_mouth():
    inside, ontable, shoe = SHOE_TX['cardshoe_inside'], SHOE_TX['card_ontable_position'], SHOE_TX['cardshoe']
    p = [inside['position'][i] + inside['scale'][i] * ontable['position'][i] for i in range(3)]
    p = [shoe['scale'][i] * p[i] for i in range(3)]
    a = shoe['yaw_rad']  # Babylon RotationY, row vectors: x' = x cos + z sin, z' = -x sin + z cos (as project.py rot_y)
    p = [p[0] * math.cos(a) + p[2] * math.sin(a), p[1], -p[0] * math.sin(a) + p[2] * math.cos(a)]
    return [round(shoe['position'][i] + p[i], 6) for i in range(3)]
SHOE = shoe_mouth()
# The origin is recovered; the destination is not: player card sets are created at runtime (createCardSet), so each flight
# still ends at the seat's bet-spot centre (the dealer's at seat5, DealerCardSetPosition), with this range for the offset.
SHOE_RANGE_M = 0.10
def flight(dst, k):
    d = d3(SHOE, dst); lo = max(d - SHOE_RANGE_M, 0.05); hi = d + SHOE_RANGE_M
    return [round(1000 * k * lo / 2.5), round(1000 * k * d / 2.5), round(1000 * k * hi / 2.5)]
JIG = 50  # nq(): 0.05 s shoe nudge before every animated card, not speed-scaled
def rate(normal, fast): return {'normal': normal, 'fast': fast}
cards = {}
for s in range(5):
    cards[f'seat{s}'] = {'normal': flight(W[f'seat{s}_main'], 1), 'fast': flight(W[f'seat{s}_main'], .5)}
cards['dealer'] = {'normal': flight(W['dealer_cards_seat5'], 1.2), 'fast': flight(W['dealer_cards_seat5'], 1.2)}
# dealer cards: fast mode halves only the hidden-card branch (offset 213741); the face-up dealer branch uses I unscaled
cards['dealer_hole'] = {'normal': flight(W['dealer_cards_seat5'], 1.2), 'fast': flight(W['dealer_cards_seat5'], .6)}
def deal_total(seats, mode):
    # dK (offset 156200): two passes; each pass deals every betting seat in order, then the dealer (up card, then hole card)
    t = [0, 0, 0]
    for _ in range(2):
        for s in seats:
            f = cards[f'seat{s}'][mode]; t = [t[i] + JIG + f[i] for i in range(3)]
    f = cards['dealer'][mode]; t = [t[i] + JIG + f[i] for i in range(3)]
    f = cards['dealer_hole'][mode]; t = [t[i] + JIG + f[i] for i in range(3)]
    return t
def band(v, tol): return [v[0] - tol, v[2] + tol] if isinstance(v, list) else [v - tol, v + tol]
beats = []
def beat(cue, key, normal, fast, kind, src, note=''):
    beats.append({'cue': cue, 'beat': key, 'kind': kind, 'source': src, 'normal_ms': normal, 'fast_ms': fast, **({'note': note} if note else {})})
beat('Deal pose', 'camera_betting_to_dealing', 0, 0, 'code-constant', 'desktop getDealingPosition animateFrom Betting duration 0 (offset ~328900)', 'desktop camera does not move for the deal; betting, dealing, insurance and payout share one pose')
beat('Card from shoe', 'shoe_nudge_per_card', JIG, JIG, 'code-constant', 'nq() 0.05 s (offset ~210000)')
for s in range(5):
    beat('Card from shoe', f'card_flight_seat{s}', cards[f'seat{s}']['normal'], cards[f'seat{s}']['fast'], 'code-formula+assumed-shoe', 'moveCardToPlayerHand: distance/2.5 m/s, fast /2 (offset 211900)', '[low, mid, high] for shoe position +-0.10 m')
beat('Dealer card', 'card_flight_dealer_up', cards['dealer']['normal'], cards['dealer']['fast'], 'code-formula+assumed-shoe', 'moveCardToDealerHand: 1.2*distance/2.5 m/s, face-up branch not speed-scaled (offset 213741)')
beat('Dealer card', 'card_flight_dealer_hole', cards['dealer_hole']['normal'], cards['dealer_hole']['fast'], 'code-formula+assumed-shoe', 'moveCardToDealerHand hidden branch, fast /2')
beat('Opening deal', 'opening_deal_total_centre_seat_only', deal_total([2], 'normal'), deal_total([2], 'fast'), 'derived-sum', 'dK order: seat pass, dealer up, seat pass, dealer hole; each card awaited')
beat('Opening deal', 'opening_deal_total_five_seats', deal_total(range(5), 'normal'), deal_total(range(5), 'fast'), 'derived-sum', 'same, seats 0..4 (server seat order; seat 0 is the player\'s far right)')
beat('Decision', 'camera_to_seat', 1000, 500, 'code-constant', 'ZM: SineEase out, 1 s / 0.5 s (offset 189733); getSeatPosition from Dealing/Insurance/PlayerSeat')
beat('Insurance', 'camera_seat_to_insurance', 1250, 625, 'code-constant', 'kM: SineEase out 1.25 s / 0.625 s; from Dealing duration 0')
beat('Insurance', 'dealer_peek_message_hold', 2000, 1000, 'code-constant', 'DealerHasBlackjack / DealerDoesNotHaveBlackjack status hold (offset 155421)')
beat('Even money', 'even_money_chip_hold', 1000, 500, 'code-constant', 'offset 151223')
beat('Decision', 'decision_window', None, None, 'code-structure', 'no countdown in the RNG client; the round waits for the player; idle camera tour after 15 s (wM(15e3), offset ~170000)', 'disconnection auto-resolve delay is server configuration (gameAutoResolveDelay), unknown')
beat('Split', 'split_lift_card', 50, 25, 'code-constant', 'liftSplitCard')
beat('Split', 'split_place_card', 140, 70, 'code-constant', 'placeSplitCard')
beat('Split', 'split_hand_slide', 140, 70, 'code-constant', 'moveSplitHand / moveSplitHandChipStack')
beat('Reveal', 'pre_reveal_pause', 1000, 0, 'code-constant', 'WN(1000) after Resolved, skipped in Fast (offset 164787)')
beat('Reveal', 'camera_to_dealer', 1000, 500, 'code-constant', 'FlyToDealerDesktop, ZM')
beat('Reveal', 'hole_card_flip', 350, 175, 'code-constant', 'openDealersCard: 0.15+0.15+0.05 s (offset 214565); cardFlip cue at start')
beat('Reveal', 'post_flip_pause', 500, 0, 'code-constant', 'WN(500), skipped in Fast')
beat('Reveal', 'dealer_draw_each', [JIG + cards['dealer']['normal'][i] for i in range(3)], [JIG + cards['dealer']['fast'][i] for i in range(3)], 'code-formula+assumed-shoe', 'per dealer hit card, sequential')
beat('Settle', 'camera_dealer_to_payout', 1250, 625, 'code-constant', 'FlyToPayoutDesktop, kM')
beat('Settle', 'payout_stack_to_hand', 480, 240, 'code-constant', 'dq: CubicEase in 0.48 s / 0.24 s')
beat('Settle', 'chip_from_rack', 600, 300, 'code-constant', 'xq: QuadraticEase in 0.6 s / 0.3 s')
beat('Settle', 'post_payout_hold', 700, 60, 'code-constant', 'after payout stacks (offset 167573); stacks animate one by one in Normal, together in Fast')
beat('Settle', 'result_hold', 1000, 1000, 'code-constant', 'unconditional 1 s before clearRound (offset 168192)')
beat('Collect', 'cards_gather', [350, 600, 850], [175, 425, 675], 'code-constant', 'each card 0.35 s / 0.175 s with random delay 0..0.5 s')
beat('Collect', 'stack_flip', 400, 200, 'code-constant', 'CardStackContainer rotation, parallel with the move')
beat('Collect', 'stack_to_holder', 600, 300, 'code-constant', 'QuadraticEase out')
beat('Collect', 'post_collect_wait', 500, 500, 'code-constant', 'await new p(500) after collectCards')
beat('Rebet', 'camera_payout_to_betting', 0, 0, 'code-constant', 'standard table: getPayoutPosition == betting pose, Betting from Payout duration 0')
beat('Rebet', 'betting_window', None, None, 'code-structure', 'no betting timer in the RNG client: bets open until the player deals (Space or DEAL); REBET / REBET+DEAL offered')
def chain(mode, draws, win):
    g = lambda k: next(b for b in beats if b['beat'] == k)[mode + '_ms']
    mid = lambda v: v[1] if isinstance(v, list) else v
    t = mid(g('pre_reveal_pause')) + g('camera_to_dealer') + g('hole_card_flip') + g('post_flip_pause') + draws * mid(g('dealer_draw_each')) + g('camera_dealer_to_payout')
    reveal_to_result = t
    if win: t += g('payout_stack_to_hand') + g('post_payout_hold')
    t += g('result_hold') + mid(g('cards_gather')) + g('stack_to_holder') + g('post_collect_wait')
    return reveal_to_result, t
derived = {}
for mode in ('normal', 'fast'):
    for draws in (0, 1, 2):
        for win in (False, True):
            r, t = chain(mode, draws, win)
            derived[f'{mode}_draws{draws}_{"win" if win else "nowin"}'] = {'resolved_to_result_ms': round(r), 'resolved_to_bets_open_ms': round(t)}
cad = {'schema_version': 1, 'campaign': 'games-blackjack-rea (2026-10-21/22), derived from client code, no live capture',
       'reference': {'bundle': BUNDLE, 'model': MODEL},
       'clock': 'ms of client animation time at 60 fps; excludes server/network latency between a command and its answering message (unmeasured)',
       'tolerance_ms': {'code-constant': 50, 'code-formula+assumed-shoe': 100, 'derived-sum': 250},
       'check': 'a timing test passes when an EDGE beat falls inside [min - tol, max + tol]; a scalar value v is the band [v, v]; a list is [low, mid, high]; null means untimed (waits for the player)',
       'playback_rates': {'offered': ['normal', 'fast'], 'default': 'normal', 'labels': {'normal': 'normal', 'fast': 'fast'},
                          'evidence': 'speed enum normal/fast/slow, blackjack offers JK=[fast, normal] (offset 865507); Speed menu in settings and the SpeedMode help chapter; persisted as blackjack.common.speedMode; default UL=Normal (constants module 3842)',
                          'fast_rule': 'Fast halves camera moves and card/chip tweens, skips the WN pauses (1000/500 ms), pays all stacks at once with a 60 ms hold, keeps the 1000 ms result hold and the 500 ms collect wait'},
       'card_flight_assumption': {'shoe_world_m': SHOE, 'range_m': SHOE_RANGE_M, 'transforms': SHOE_TX,
                                  'source': 'setupShoeTask (offset 757623) local transforms composed through the desktop.cardshoe.2ff10ce4.babylon hierarchy cardshoe > cardshoe_inside > card_ontable_position (BJ-19 C6)',
                                  'why': 'the origin is the card mouth as the client places it; the range covers the card-set offsets from the bet-spot centres, which are created at runtime and not in the retained model',
                                  'superseded': 'BJ-19 replaced the earlier assumed origin [0.40, 0.95, 0.30] (dealer\'s left, from the marketing still), 0.0098 m from the recovered one'},
       'beats': beats, 'derived_round_chains': derived}
json.dump(cad, open(f'{out}/cadence-bands.json', 'w'), indent=1)
R = lambda deg: round(math.radians(deg), 5)
cam = {'source': BUNDLE, 'conventions': 'Babylon ArcRotateCamera, left-handed, alpha around +Y (270 deg = camera on -Z looking +Z, i.e. from the player side), beta from +Y, radius m, fov vertical (FOVMODE_VERTICAL_FIXED) in radians. Table felt at y=0.932 m; table centre (circle_center) [0, 0.918, 0.320]; seats on an arc of radius 0.754 m around it at -60,-30,0,30,60 deg (seat 0 = player right)',
       'easing': {'kM': 'SineEase EASEOUT 1.25 s normal / 0.625 s fast', 'ZM': 'SineEase EASEOUT 1.0 s / 0.5 s', 'default': '1 s when no animateFrom entry', 'class_map': 'kc=SineEase, E8=ExponentialEase(2), fA=QuadraticEase, vm=CubicEase (commons.rng module 22056)'},
       'desktop_poses': {
         'betting': {'target_m': [0, .5, .24], 'alpha_deg': 270, 'beta_deg': 43, 'radius_m': 3.21, 'fov_vertical_deg': 22.3, 'animate_from': {'GoLiveDoor': 'kM', 'LightningGoLive': 'kM', 'Payout': 'duration 0'}},
         'dealing': {'same_as': 'betting', 'animate_from': {'Betting': 'duration 0'}},
         'insurance': {'same_as': 'betting', 'animate_from': {'Dealing': 'duration 0', 'PlayerSeat': 'kM'}},
         'seat': {'target_m': [0, .465, .32], 'alpha_deg': '270 - seat_angle (seat_angle = 30*(seat-2))', 'beta_deg': 49.5, 'radius_m': 2.4, 'fov_vertical_deg': 22.5, 'tablet': {'beta_deg': 48.2, 'radius_m': 2.6, 'target_y_m': .36}, 'animate_from': {'Dealing': 'ZM', 'Insurance': 'ZM', 'PlayerSeat': 'ZM'}},
         'dealer': {'target_m': [0, .4, .24], 'alpha_deg': 270, 'beta_deg': 30, 'radius_m': 2.5, 'fov_vertical_deg': 22.3, 'animate_from': {'Dealing': 'ZM', 'Insurance': 'ZM', 'PlayerSeat': 'ZM'}},
         'payout': {'same_as': 'betting', 'animate_from': {'DealerSeat': 'kM'}},
         'intro': {'duration_s': 4.5, 'from': {'target_m': [0, .94, .24], 'beta_deg': 77, 'radius_m': 9.3}, 'to': 'betting', 'easing': 'beta/radius SineEase, radius in ExponentialEase', 'fov_vertical_deg': 22.3},
         'idle_tour': {'after_idle_ms': 15000, 'loop_s': 158, 'pose': 'betting', 'alpha_deg_keys': [210, 230, 290, 290], 'radius_keys_m': [1.6, 1.4, 1.5, .5, .5, 1.5, 1.8], 'note': 'disabled by flyCameraMode or the idle_animation_disabled config'}},
       'phone_landscape_portrait': 'separate tables (QM class, offsets 190212-197000): betting beta 35 deg r 2.1 fov .8 (landscape); portrait beta 18 deg r 3.27; not used at 1440x810 / 1024x576',
       'path_through_a_round': ['intro (first load, 4.5 s)', 'betting', 'dealing (no move)', 'insurance if dealer Ace (no move from dealing)', 'seat of the active hand (1.0 s) for each decision; next seat 1.0 s', 'dealer (1.0 s) for hole card and draws', 'payout (1.25 s) = betting pose, results and chips', 'betting (no move)'],
       'projected_views_px': {res: {cn: {k: v for k, v in proj['views'][res][cn]['px'].items() if not k.startswith(('chiprack', 'gamebutton_dummy'))} for cn in ('betting_dealing_insurance_payout', 'dealer', 'seat0', 'seat1', 'seat2', 'seat3', 'seat4')} for res in ('1440x810', '1024x576')},
       'validation': 'betting-pose projection at 1440 wide reproduces the WIP click map in tools/layout.json (measured on the reference at 1440x900, canvas 16:9 offset 23 px): seat main spots within 3 px (x) and 2 px (y, after a constant 23 px canvas offset), Perfect Pairs and 21+3 spots within 5 px'}
json.dump(cam, open(f'{out}/camera-targets.json', 'w'), indent=1)
lay = {'method': 'projection (tools/project.py) of the reference table descriptor anchors through the desktop camera poses; canvas assumed to fill a 16:9 viewport (1440x810, 1024x576). Spots: main 0.090x0.102 m, side 0.057x0.102 m (graph mesh extents); controls are 3D meshes on the table (deal/hit/stand/double/split buttons at gamebutton_dummy*, chip selector at dummy_chips) and follow the camera',
       'validation': cam['validation'], 'records': {}}
for res in ('1440x810', '1024x576'):
    v = proj['views'][res]; s = proj['sizes'][res]
    b = v['betting_dealing_insurance_payout']['px']
    lay['records'][res] = {
      'canvas': [0, 0] + list(map(int, res.split('x'))),
      'felt_share': {cn: s[cn]['felt']['share_of_frame'] for cn in s}, 'felt_bbox_px': {cn: s[cn]['felt']['bbox_px'] for cn in s},
      'table_rim_share': {cn: s[cn]['table_rim']['share_of_frame'] for cn in s},
      'betting_view': {'seats_main_px': [b[f'seat{l}_main'] for l in range(5)], 'seats_pp_px': [b[f'seat{l}_pp'] for l in range(5)], 'seats_21p3_px': [b[f'seat{l}_213'] for l in range(5)],
                       'dealer_cards_px': b['dealer_cards_seat5'], 'chip_rack_px': [b[f'chiprack0{i}_dummy'] for i in range(10)], 'chip_selector_center_px': b['chip_selector_center'],
                       'game_buttons_px': {k.replace('gamebutton_dummy', ''): b[k] for k in sorted(b) if k.startswith('gamebutton_dummy')}, 'game_buttons_center_px': b['game_buttons_center']},
      'sizes_px': {cn: {k: s[cn][k] for k in ('main_spot_px_wh', 'side_spot_px_wh', 'chip_px_wh_scale1', 'decision_button_frame_px_wh_scale1')} for cn in s},
      'size_notes': 'chip and button sizes are at mesh scale 1 (chip disc 0.040 m, button frame 0.129 m); the runtime panel scale is unknown, so treat them as lower-confidence than spot sizes'}
lay['wip_reference_clicks_1440x900'] = {'source': 'tools/layout.json (earlier capture node, reference live, viewport 1440x900)', 'chip_1usd': [604, 663], 'seats': [[220, 367], [408, 530], [720, 595], [1030, 530], [1218, 367]], 'pp_seat2': [660, 592], 't213_seat2': [778, 592]}
json.dump(lay, open(f'{out}/layout.json', 'w'), indent=1)
snd = {'source': BUNDLE, 'module': '11866 (sound cue functions) + ECAS sound provider (static.egcdn.com/frontend/sound-tech/ecas-distribution/provider.3746b8f0.js)', 'cues': [
  {'id': 'moveCardToHand', 'when': 'start of every animated card flight (player and dealer), before the 50 ms shoe nudge'},
  {'id': 'cardFlip', 'when': 'card lands face up (end of flight); hole-card turn starts; card collection starts (playCollectCardsSound also maps to cardFlip)'},
  {'id': 'chipWin', 'when': 'each payout chip stack animates to the hand (playChipWinSound)'},
  {'id': 'Chipstack (I.Wo.Chipstack)', 'when': 'a hand loses at settlement or busts/surrenders during decisions (chips swept)'},
  {'id': 'PlaceChip', 'when': 'an accepted chip placement'}, {'id': 'ClickingFail', 'when': 'refused action: chip over limit / not enough balance, Undo or Double-bet with nothing to undo/double'},
  {'id': 'ClickUIButton', 'when': 'double-bet button press when enabled'}, {'id': 'RepeatDouble', 'when': 'rebet / double-bet applied'}, {'id': 'Undo', 'when': 'undo accepted'},
  {'id': 'hit / stand / double / split', 'when': 'the matching decision button press (also insurance yes=hit cue, no=stand cue)'},
  {'id': 'placeBetsVoice', 'when': 'bets open after the round is cleared ("Place your bets")'}, {'id': 'betsRejectedVoice', 'when': 'bet placement error while bets open'},
  {'id': 'youWinVoice', 'when': 'total win > 0 with a Win/Blackjack result'}, {'id': 'youWin', 'when': 'same moment, when the no-voice-over flag is set'},
  {'id': 'language_<lang>', 'when': 'greeting voice on load unless no_voice_over'}, {'id': 'lightningMultiplierSound', 'when': 'Lightning variant only'}],
  'timing': 'cue times follow the beats in cadence-bands.json; no audio was recorded, so gains, durations and onset offsets are unknown'}
json.dump(snd, open(f'{out}/sound-cues.json', 'w'), indent=1)
gram = {'source': BUNDLE, 'controls': {
  'chips': 'six presets in the 2026-10-12 config ($0.50 $1 $2 $5 $25 $100), default $1; 3D chip selector attached to the camera; digit-key shortcut (CLIENT_SHORTCUT_CHIP, key match)',
  'bet_spots': 'per seat Main, Perfect Pairs (player-left of Main) and 21+3 (player-right); triggers pulse (alpha 0.7*sin) while bettable; states Hidden / VisibleAnimated / VisibleStatic / VisibleUnbettable',
  'deal': 'DEAL 3D button; Space starts the round (CLIENT_SHORTCUT_SPACEBAR_START_ROUND)', 'rebet': 'REBET then REBET+DEAL; Space repeats (SPACEBAR_REPEAT / SPACEBAR_REBET)',
  'double_bet': 'DOUBLE (doublebet) doubles the whole book before the deal; refused with ClickingFail and a "not enough money" tooltip',
  'undo': 'UNDO button; Delete/Backspace or Ctrl/Cmd+Z undo one; holding (200 ms) undo or Delete clears all (CLIENT_PRESSED_UNDO_ALL / SHORTCUT_DELETE_CLEARALL)',
  'decisions': 'HIT, STAND, DOUBLE, SPLIT (and SURRENDER, EARLY CASH OUT when enabled) as 3D buttons at the game-button anchors around the centre; insurance YES/NO; even money EVENMONEY/NOEVENMONEY',
  'shortcut_timing': 'keydown debounced 100 ms (leading), action fires on keyup, hold threshold 200 ms; key repeat ignored',
  'tooltips': 'bet-spot tooltips (limits) auto-hide after 1800 ms', 'side_bets_toggle': 'settings: side bets on/off (blackjack.common.sideBetsEnabled), early cash out shown (blackjack.common.showEarlyCashOut)',
  'refusals': 'ClickingFail cue plus tooltip/status; bet errors while bets open play betsRejectedVoice'},
  'status_messages': ['MakeYourBets', 'Decision', 'Insurance', 'DealerHasBlackjack', 'DealerDoesNotHaveBlackjack', 'DealerWins'],
  'hand_markers': ['pending', 'stand', 'bust', 'bj', 'noMoreCards', 'surrender', 'evenMoney', 'earlyCashOut', 'win', 'lose', 'push', 'insuranceWon'],
  'result_message': 'win / push / insurance / earlyCashOut / surrender classes; the win amount is shown at the payout pose before chips move'}
json.dump(gram, open(f'{out}/interaction-grammar.json', 'w'), indent=1)
print(json.dumps(derived, indent=0)); print([ (b['beat'], b['normal_ms'], b['fast_ms']) for b in beats if 'opening' in b['beat'] or 'flight' in b['beat']])
