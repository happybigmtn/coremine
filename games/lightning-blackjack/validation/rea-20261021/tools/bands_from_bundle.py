"""Build games/lightning-blackjack/validation/cadence-bands.json from bundle-constants.json (standard library only).

Usage: python3 bands_from_bundle.py [bundle-constants.json] [cadence-bands.json]

The 2026-10-22 resume could not play the public demo from its machine (the product page says free-play demo
mode is not available in that jurisdiction), and the 2026-10-21 run's timed captures did not survive the move
between machines. So every band here is CODE-DERIVED: the duration literal read from the shipped bundle, with
n = 0 observed rounds. Rows built from a flight formula whose scene distance was not recovered keep a known
lower bound and max_ms = null. Composite rows add literals in an order inferred from the triggers recorded in
bundle-constants.json; they are labelled 'inferred-sequence'. Replace any row with measured values when a live
campaign runs (aggregate.py writes the observed format).
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
src = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, '..', 'bundle-constants.json')
dst = sys.argv[2] if len(sys.argv) > 2 else os.path.join(HERE, '..', '..', 'cadence-bands.json')
B = json.load(open(src))
W = B['round_waits']
CARDS = B['cards']
SRC = 'bundle ' + B['source']['bundle'] + ' (code-derived literal, not observed)'
SEQ = 'inferred-sequence: sum of bundle literals in the trigger order of bundle-constants.json (not observed)'


_SAME = object()


def row(lo, hi=_SAME, *, kind='scene', anchor, beat, source=SRC, note=None, med=_SAME):
    """One phase. hi defaults to lo (a single literal); pass hi=None for an open-ended row."""
    hi = lo if hi is _SAME else hi
    med = (lo if hi == lo else None) if med is _SAME else med
    r = {'min_ms': lo, 'median_ms': med, 'max_ms': hi, 'n': 0, 'source': source, 'kind': kind, 'anchor': anchor, 'beat': beat}
    if note:
        r['note'] = note
    return r


def half(x):
    return None if x is None else x / 2


def phases(rate):
    fast = rate == 'fast'
    f = (lambda x: half(x)) if fast else (lambda x: x)
    skip = (lambda x: 0) if fast else (lambda x: x)
    collect = CARDS['collect']
    c_lo = f(collect['per_card_ms'] + collect['random_start_delay_ms'][0] + collect['stack_flip_ms'] + collect['move_to_discard_ms'] + collect['dispose_after_ms'])
    c_hi = f(collect['per_card_ms'] + collect['random_start_delay_ms'][1] + collect['stack_flip_ms'] + collect['move_to_discard_ms'] + collect['dispose_after_ms'])
    hole = f(CARDS['hole_card_reveal']['total'])
    nudge = f(CARDS['shoe_nudge'])
    P = {}
    P['commit_camera_to_dealing'] = row(0, kind='camera', anchor='DEAL pressed', beat='desktop: dealing pose = betting pose, target set without a move')
    P['card_flight_player'] = row(nudge, None, anchor='previous card landed (CardHasDealt)', beat='a player card leaves the shoe and lands (cards are serial: P1, D up, P2, D hole)',
                                  note='open-ended: shoe nudge %g ms + distance(shoe, slot) / 2.5 m/s%s; the scene distance was not recovered, so max is unknown' % (nudge, ' (halved at Fast)' if fast else ''))
    P['card_flight_dealer'] = row(nudge, None, anchor='previous card landed (CardHasDealt)', beat="a dealer card leaves the shoe and lands (1.2 x the player's flight time; the face-down hole card moves straight)",
                                  note='open-ended: shoe nudge %g ms + 1.2 x distance / 2.5 m/s; distance not recovered' % nudge)
    P['camera_betting_to_seat'] = row(f(1000), kind='camera', anchor='first decision offered', beat='FlyToSeatDesktop, SineEase ease-out; frames the multiplier plaques')
    P['dealer_peek_message'] = row(W['dealer_peek_message']['fast'] if fast else W['dealer_peek_message']['ms'], kind='dom', anchor='insurance answered, peek result known',
                                   beat='DEALER HAS / DOES NOT HAVE BLACKJACK message (up card Ace only)')
    P['even_money_hold'] = row(W['even_money_hold']['fast'] if fast else W['even_money_hold']['ms'], kind='dom', anchor='even money taken', beat='even-money hold')
    P['split_lift_and_place'] = row(f(CARDS['split']['lift_ms'] + CARDS['split']['place_ms']), anchor='SPLIT accepted', beat='second card lifts (50 ms) and moves to the new hand slot (140 ms); the two deals follow')
    P['wait_after_last_decision'] = row(skip(W['after_last_decision']['ms']), kind='dom', anchor='last decision (or final card) landed', beat='hold before the dealer turn' + (' (skipped at Fast)' if fast else ''))
    P['camera_seat_to_dealer'] = row(f(1000), kind='camera', anchor='wait_after_last_decision ends', beat='FlyToDealerDesktop, SineEase ease-out')
    P['hole_card_reveal'] = row(hole, anchor='camera at dealer pose (inferred)', beat='hole card turns: 150 + 150 + 50 ms steps, cardFlip')
    P['wait_after_hole_before_draws'] = row(skip(W['after_hole_reveal_before_draws']['ms']), kind='dom', anchor='hole card revealed', beat='hold before the dealer draws' + (' (skipped at Fast)' if fast else ''))
    P['camera_dealer_to_payout'] = row(f(1250), kind='camera', anchor="dealer's last card landed", beat='FlyToPayoutDesktop, SineEase ease-out; payout pose = seat pose')
    P['hold_after_chip_payouts'] = row(W['after_chip_payouts']['fast'] if fast else W['after_chip_payouts']['ms'], kind='dom', anchor='chip payouts placed', beat='hold after any payout (wins and pushes only)')
    P['wait_before_collect'] = row(f(W['before_collect']), kind='dom', anchor='payout hold ends (or result, on a loss)', beat='hold before the cards are collected',
                                   source=SRC + ('; Fast value assumed halved (no explicit fast literal recorded)' if fast else ''))
    P['collect_cards'] = row(c_lo, c_hi, anchor='wait_before_collect ends', beat='cards gathered: per card 350 ms after a random 0-500 ms start, stack flip 400, move to discard 600, dispose after 500',
                             source=SRC + '; serial composition inferred')
    P['wait_after_collect'] = row(f(collect['wait_after_ms']), kind='dom', anchor='cards collected', beat='hold after the collection')
    P['lightning_strike'] = row(W['winning_lightning_strike']['fast'] if fast else W['winning_lightning_strike']['ms'], kind='scene', anchor='after collection (a win while a plaque is lit)',
                                beat='strike from the lit plaque to the bet spot, lightningMultiplierSound; the plaque value becomes the carried multiplier')
    P['camera_payout_to_betting'] = row(f(1250), kind='camera', anchor='collection and any strike done', beat='FlyToBettingDesktop, SineEase ease-out; bets open')
    # composites
    to_hole = P['wait_after_last_decision']['min_ms'] + P['camera_seat_to_dealer']['min_ms'] + hole
    P['last_decision_to_hole_revealed'] = row(to_hole, kind='composite', anchor='last decision landed', beat='wait + camera to dealer + hole reveal', source=SEQ)
    tail_lo = P['camera_dealer_to_payout']['min_ms'] + P['wait_before_collect']['min_ms'] + c_lo + P['wait_after_collect']['min_ms'] + P['camera_payout_to_betting']['min_ms']
    tail_hi = tail_lo - c_lo + c_hi
    P['last_dealer_card_to_bets_open_loss'] = row(tail_lo, tail_hi, kind='composite', anchor="dealer's last card landed", beat='losing hand: camera to payout, hold, collect, camera to betting', source=SEQ)
    win_extra = P['hold_after_chip_payouts']['min_ms']
    # The chip payout flight was not recovered, so a winning tail has a known lower bound and no
    # upper bound or median (open-ended, like the card flights; LJ-16, Codex e38a85e9 B2).
    open_win = 'none: open-ended, the chip payout flight was not recovered, so no upper bound or median is known'
    P['last_dealer_card_to_bets_open_win'] = row(tail_lo + win_extra, None, kind='composite', anchor="dealer's last card landed", med=None,
                                                  beat='winning hand, no lit plaque: + payout hold (chip payout flight itself not recovered, so this is a lower bound only)', source=SEQ)
    P['last_dealer_card_to_bets_open_win']['median_basis'] = open_win
    strike = P['lightning_strike']['min_ms']
    P['last_dealer_card_to_bets_open_win_strike'] = row(tail_lo + win_extra + strike, None, kind='composite', anchor="dealer's last card landed", med=None,
                                                         beat='winning hand on a lit plaque: + strike (lower bound only)', source=SEQ)
    P['last_dealer_card_to_bets_open_win_strike']['median_basis'] = open_win
    P['stand_no_draw_round_tail_loss'] = row(to_hole + tail_lo, to_hole + tail_hi, kind='composite', anchor='STAND pressed (dealer stands on the hole card)',
                                             beat='last decision to bets open when the dealer draws nothing and the player loses', source=SEQ)
    for r in P.values():  # ranged rows: their only spread is the collect's random 0-500 ms start
        if r['min_ms'] is not None and r['max_ms'] is not None and r['min_ms'] != r['max_ms']:
            r['median_ms'] = (r['min_ms'] + r['max_ms']) / 2
            r['median_basis'] = 'midpoint: the spread is the collect random start, assumed uniform over its range'
    return P


def device_cameras():
    cam = B['camera']
    pp = cam['phone_portrait_poses']['moves']; pl = cam['phone_landscape_poses']['moves']
    d = {'desktop': {m['from'] + '_to_' + m['to']: m['duration'] for m in cam['desktop_moves']},
         'phone_portrait': pp, 'phone_landscape': pl}
    return d


cad = {
    'schema_version': 1,
    'campaign': 'games-local REA Lightning Blackjack 2026-10-21 (resumed 2026-10-22)',
    'game': 'lightning-blackjack',
    'reference': 'https://games.evolution.com/first-person/first-person-lightning-blackjack/',
    'status': 'code-derived only: 0 live rounds measured. The 2026-10-22 machine is refused the demo (jurisdiction notice) and the 2026-10-21 timed captures were lost with the other machine. Every row is a literal from the shipped bundle or a sum of literals; n = 0 throughout.',
    'identity': {'bundle': B['source']['bundle'], 'bundle_sha256': B['source']['bundle_sha256'],
                 'commons_sha256': B['source']['commons_sha256'], 'sound_config_sha256': B['source']['sound_config_sha256'],
                 'constants_file': 'games/lightning-blackjack/validation/rea-20261021/bundle-constants.json',
                 'generator': 'games/lightning-blackjack/validation/rea-20261021/tools/bands_from_bundle.py'},
    'clock': 'ms. Each phase is a duration from its anchor. Code-derived rows have min = median = max = the literal; open-ended rows (flight time depends on an unrecovered scene distance) give the known lower bound and max_ms null; composite rows sum literals and are labelled inferred-sequence.',
    'tolerance_ms': {'dom': 100, 'scene': 100, 'camera': 150, 'composite': 300},
    'check': 'an EDGE beat passes a row when it falls inside [min_ms - tolerance, max_ms + tolerance] (max_ms null: no upper bound). These rows bound the reference engine\'s configured motion; they are not observed jitter bands, so tests should treat them as targets with the stated tolerance until a measured campaign replaces them.',
    'playback_rates': {
        'offered': ['normal'],
        'in_code': ['fast', 'normal'],
        'note': B['playback']['enabled_by'] + '. The fast profile below is what the client would run if a table enabled it (' + B['playback']['fast_rule'] + '); it is not offered by this table and EDGE has no reference rate to match for its own Turbo.'},
    'profiles': {
        'normal': {'offered': True, 'phases': phases('normal')},
        'fast': {'offered': False, 'phases': phases('fast')},
    },
    'camera_moves_by_device_ms': device_cameras(),
    'other_timers_ms': {
        'intro_tour_lightning': B['camera']['intro_tour_lightning']['duration'],
        'idle_tour_starts_after': B['camera']['idle_tour']['starts_after_idle_ms'],
        'idle_tour_loop_lightning': B['camera']['idle_tour']['lightning_duration_s'] * 1000,
        'auto_stand_after_disconnection': B['round_waits']['auto_decision_after_s'] * 1000,
    },
    'observed_witnesses': [
        {'id': 'LBJ-NORMAL-001', 'build': 'rngblackja.lightning.b946f860.js', 'what': 'one complete ordinary journey (page ready, $1 Main + fee, Stand on 20, dealer bust, settlement, Rebet restored) spans 40.18 s of recorded frames (407 variable-cadence frames)',
         'source': 'games/lightning-blackjack/validation/capture-index.json recording.first_timestamp/last_timestamp', 'use': 'sanity ceiling only: includes betting and driver time; no per-phase beats were indexed'},
    ],
}
json.dump(cad, open(dst, 'w'), indent=1)
print('wrote', dst, {k: len(v['phases']) for k, v in cad['profiles'].items()})
