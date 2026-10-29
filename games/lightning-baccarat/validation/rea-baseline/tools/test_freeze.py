"""Tests for the cadence freeze (LB-CX, Codex d2511838). Standard library only.

Run from the repository root:
  python3 -I -m unittest discover -s games/lightning-baccarat/validation/rea-baseline/tools -p 'test_*.py'
"""
import json
import os
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = os.path.dirname(HERE)
ROUNDS = os.path.join(BASE, 'rounds.jsonl')
BANDS = os.path.join(BASE, '..', 'cadence-bands.json')
sys.path.insert(0, HERE)

import freeze  # noqa: E402


def rounds():
    return [json.loads(line) for line in open(ROUNDS)]


def line(n):
    """rounds.jsonl is 1-indexed in the review."""
    return rounds()[n - 1]


def beat(name):
    for _cue, b, _kind, _anchor, how in freeze.BEATS:
        if b == name:
            return lambda r: freeze.value(r, how)
    raise KeyError(name)


class HandIntegrity(unittest.TestCase):
    def test_accepts_a_clean_four_card_hand(self):
        r = line(1)  # desktop-c1 r1: P,B,P,B; TH 4H v JS 8H; 4 v 8; Banker
        self.assertEqual(freeze.validate_hand(r), [])

    def test_rejects_desktop_c2_r16_opening_sides_and_winner(self):
        r = line(34)
        self.assertEqual((r['session'], r['round']), ('desktop-c2', 16))
        reasons = freeze.validate_hand(r)
        self.assertIn('opening sides not P,B,P,B', reasons)
        self.assertIn('winner inconsistent with totals', reasons)

    def test_rejects_portrait_c1_r11_mixed_with_lightning_cards(self):
        r = line(67)
        self.assertEqual((r['session'], r['round']), ('portrait-c1', 11))
        reasons = freeze.validate_hand(r)
        self.assertIn('opening sides not P,B,P,B', reasons)
        self.assertIn('winner inconsistent with totals', reasons)
        self.assertIn('a hand holds fewer than 2 or more than 3 cards', reasons)
        # its table absorbed three Lightning cards (TH, 8C, 3S): the Lightning list is not trusted either
        self.assertFalse(freeze.lightning_clean(r))

    def test_a_shared_settled_stamp_alone_is_the_phone_not_a_defect(self):
        r = next(x for x in rounds() if (x['session'], x['round']) == ('portrait-c1', 1))
        self.assertEqual(len({c['settled'] for c in r['lightning']}), 1)
        self.assertTrue(freeze.lightning_clean(r))  # the phone settles the whole row at once
        self.assertTrue(freeze.lightning_clean(line(34)))  # one legitimately matched face (KD)

    def test_rejects_three_card_incomplete_hands(self):
        for n, key in ((36, ('desktop-c2', 18)), (48, ('desktop-nomusic-c1', 12))):
            r = line(n)
            self.assertEqual((r['session'], r['round']), key)
            self.assertIn('table card count != 4 + third cards', freeze.validate_hand(r))

    def test_rejects_totals_that_do_not_follow_from_the_cards(self):
        r = dict(line(1), totals={'player': 5, 'banker': 8})
        self.assertIn('computed totals != recorded totals', freeze.validate_hand(r))

    def test_rejects_a_table_card_carrying_a_lightning_card_id(self):
        r = json.loads(json.dumps(line(1)))
        r['table'][0]['id'] = r['lightning'][0]['id']
        self.assertIn('a table card carries a Lightning card id', freeze.validate_hand(r))


class ThirdCardEligibility(unittest.TestCase):
    """LB-CX3 (Codex c447b6ae): a reconstructed hand must be a shape the Rust dealer can deal
    (src/baccarat/rules.rs deal, lines 187-208; banker_draw, lines 135-148)."""

    def hand(self, player, banker):
        r = json.loads(json.dumps(line(1)))
        tp, tb = (sum(map(freeze.points, h)) % 10 for h in (player, banker))
        r['hands'] = {'player': player, 'banker': banker}
        r['totals'] = {'player': tp, 'banker': tb}
        r['winner'] = 'PLAYER' if tp > tb else 'BANKER' if tb > tp else 'TIE'
        r['third_cards'] = [{'side': 'player'}] * (len(player) - 2) + [{'side': 'banker'}] * (len(banker) - 2)
        r['n_table_cards'] = len(player) + len(banker)
        r['table'] = [{'card': c, 'id': f't{i}'} for i, c in enumerate(player + banker)]
        return r

    def test_rejects_portrait_c1_r13_where_player_stood_on_3(self):
        r = line(69)
        self.assertEqual((r['session'], r['round']), ('portrait-c1', 13))
        self.assertIn('Player stood on 0-5 without a natural', freeze.validate_hand(r))


    def test_rejects_a_player_who_draws_on_6_or_7(self):
        # Player 6 (2S 4S), Banker 2 (AC AD): Player must stand; Banker then draws (0-5)
        self.assertIn('Player drew on 6 or 7', freeze.validate_hand(self.hand(['2S', '4S', '5H'], ['AC', 'AD', '3H'])))

    def test_rejects_a_third_card_after_a_natural(self):
        # Banker natural 9 (4D 5D) ends the coup even though the Player holds 0
        self.assertIn('a natural was dealt a third card', freeze.validate_hand(self.hand(['TS', 'KS', '2H'], ['4D', '5D'])))

    def test_rejects_a_banker_who_draws_where_its_table_stands(self):
        # Player 3 draws 8 (P 11 = 1); Banker 3 must stand on a Player third card of 8
        self.assertIn('Banker drew where its table stands', freeze.validate_hand(self.hand(['AS', '2S', '8H'], ['KD', '3D', '4C'])))

    def test_rejects_a_banker_who_stands_where_its_table_draws(self):
        # Player 2 draws 7 (P 9); Banker 6 must draw on a Player third card of 6 or 7
        self.assertIn('Banker stood where its table draws', freeze.validate_hand(self.hand(['AS', 'AH', '7H'], ['2D', '4D'])))

    def test_accepts_legal_third_card_shapes(self):
        for player, banker in ((['AS', '2S', '8H'], ['KD', '3D']),    # Banker 3 stands on an 8
                               (['AS', 'AH', '7H'], ['2D', '4D', '9C']),  # Banker 6 draws on a 7
                               (['3S', '3H'], ['2D', '3D', '9C']),     # Player stands on 6, Banker draws on 5
                               (['3S', '4H'], ['3D', '3C']),           # both stand
                               (['4S', '5H'], ['2D', '2C'])):          # Player natural 9
            self.assertEqual(freeze.validate_hand(self.hand(player, banker)), [], (player, banker))

    def test_the_python_mirror_agrees_with_rust_over_every_hand_shape(self):
        # third-card-shapes.json is written and checked by tests/lightning_baccarat_rea_admission.rs,
        # which replays each shape through src/baccarat/rules.rs deal
        shapes = json.load(open(os.path.join(HERE, 'third-card-shapes.json')))['shapes']
        self.assertEqual(len(shapes), 10 * 10 * 11 * 2)
        rank = lambda v: 'T' if v == 0 else 'A' if v == 1 else str(v)
        for tp, tb, p3, b3, legal in shapes:
            player = [rank(tp) + 'S', 'KS'] + ([rank(p3) + 'H'] if p3 is not None else [])
            banker = [rank(tb) + 'D', 'KD'] + (['AC'] if b3 else [])
            self.assertEqual(freeze.third_card_reasons(player, banker) == [], legal, (player, banker))
        self.assertEqual(sum(s[4] for s in shapes), 532)

class Admission(unittest.TestCase):
    def test_rejected_hands_never_feed_hand_dependent_beats_or_card_branches(self):
        adm = freeze.admit([r for r in rounds() if r['device'] == 'desktop'])
        rejected = {(r['session'], r['round']) for r, _ in adm.rejected}
        self.assertTrue({('desktop-c2', 16), ('desktop-c2', 18), ('desktop-nomusic-c1', 12)} <= rejected)
        for r in adm.hand_rows:
            self.assertEqual(freeze.validate_hand(r), [])

    def test_a_round_with_an_unclean_lightning_list_is_excluded_entirely(self):
        adm = freeze.admit([r for r in rounds() if r['device'] == 'portrait'])
        keys = {(r['session'], r['round']) for r in adm.rows}
        self.assertNotIn(('portrait-c1', 11), keys)


class LightningCadence(unittest.TestCase):
    def synthetic(self, settle_after):
        firsts = [1000, 1250, 1500, 1750]
        lightning = [{'card': c, 'id': f'id{i}', 'first': f, 'settled': f + settle_after, 'multiplier': 2}
                     for i, (c, f) in enumerate(zip(['2S', '3S', '4S', '5S'], firsts))]
        return {'n_lightning': 4, 'lightning': lightning, 'lightning_first': 1000,
                'lightning_last_settled': 1750 + settle_after}

    def test_per_card_interval_is_first_to_first_whatever_the_settling(self):
        interval = beat('lightning_per_card_interval')
        self.assertEqual(interval(self.synthetic(100)), 250)
        self.assertEqual(interval(self.synthetic(900)), 250)

    def test_settle_duration_follows_the_settling(self):
        settle = beat('lightning_settle_duration')
        self.assertEqual(settle(self.synthetic(100)), 100)
        self.assertEqual(settle(self.synthetic(900)), 900)

    def test_desktop_c1_r1_interval_is_216_ms(self):
        self.assertEqual(beat('lightning_per_card_interval')(line(1)), 216.0)


class CadenceCheckCrossesTheRounds(unittest.TestCase):
    def run_check(self, bands):
        return subprocess.run([sys.executable, '-I', os.path.join(HERE, 'check_cadence.py'), bands, '--rounds', ROUNDS],
                              capture_output=True, text=True)

    def test_check_fails_when_a_card_branch_counts_a_rejected_round(self, ):
        bands = json.load(open(BANDS))
        row = next(b for b in bands['profiles']['normal']['desktop']['beats']
                   if b['beat'] == 'result_banner' and b['branch'] == 'cards4')
        row['observed']['max'] = 10259.0  # desktop-c2 r16's banner, a rejected hand
        row['observed']['n'] += 1
        path = os.path.join(os.environ.get('TMPDIR_LB', HERE), '.test-bands.json')
        try:
            json.dump(bands, open(path, 'w'))
            out = self.run_check(path)
        finally:
            os.remove(path)
        self.assertNotEqual(out.returncode, 0, out.stdout)
        self.assertIn('desktop/result_banner/cards4', out.stdout)

    def test_the_frozen_bands_pass_the_cross_check(self):
        out = self.run_check(BANDS)
        self.assertEqual(out.returncode, 0, out.stdout)


class Refreeze(unittest.TestCase):
    def test_refreezing_carries_each_sound_row_note_once(self):
        tmp = os.environ.get('TMPDIR_LB', HERE)
        out_c, out_d = os.path.join(tmp, '.test-c.json'), os.path.join(tmp, '.test-d.json')
        try:
            subprocess.run([sys.executable, '-I', os.path.join(HERE, 'freeze.py'), out_c, out_d, '--rounds', ROUNDS,
                            '--keep-audio-from', f"{BANDS},{os.path.join(BASE, 'distributions.json')}"], check=True)
            beats = json.load(open(out_c))['profiles']['normal']['desktop']['beats']
        finally:
            for f in (out_c, out_d):
                if os.path.exists(f): os.remove(f)
        notes = [b['note'] for b in beats if b['kind'] == 'audio']
        self.assertTrue(notes)
        for n in notes:
            self.assertEqual(n.count('carried from the 2026-10-21 freeze unrecomputed'), 1, n)

if __name__ == '__main__':
    unittest.main()
