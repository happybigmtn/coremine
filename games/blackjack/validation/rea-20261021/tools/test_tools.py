#!/usr/bin/env python3
"""Offline fixtures for analyse.py and freeze.py (BJ-19 C3, C4, C5):
python3 -m unittest test_tools   (from tools/). Each case writes a tiny session the way session.mjs
does, runs the tools as the campaign does, and reads their output."""
import json, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
C = 1_000_000  # the DEAL input's epoch ms
DEALER_Y, PLAYER_Y = 250, 570


def scores(dealer, player, px=720):
    return f'{dealer}@700,{DEALER_Y} {player}@{px},{PLAYER_Y}'


def session(tmp, name, obs, rounds, ws=()):
    d = os.path.join(tmp, name)
    os.makedirs(d)
    json.dump({'profile': 'wide', 'flags': [], 'obsLog': obs, 'inputs': [], 'rounds': rounds, 'frameTimes': []}, open(f'{d}/session.json', 'w'))
    json.dump(list(ws), open(f'{d}/ws.json', 'w'))
    return d


def resolved(t):
    return {'t': t, 'ts': t / 1000, 'dir': 'in', 'len': 10, 'type': 'Resolved',
            'msg': {'payload': {'details': {'resolvedPayload': {'dealerCards': {'first': {'card': 'TS'}}, 'seatCards': []}}}}}


def analyse(d):
    out = subprocess.run([sys.executable, '-I', os.path.join(HERE, 'analyse.py'), d], check=True, capture_output=True, text=True).stdout
    open(f'{d}/rounds.jsonl', 'w').write(out)
    return [json.loads(l) for l in out.splitlines() if l.strip()]


def freeze(tmp, *dirs):
    out = os.path.join(tmp, 'frozen')
    os.makedirs(out, exist_ok=True)
    subprocess.run([sys.executable, '-I', os.path.join(HERE, 'freeze.py'), out, *dirs], check=True, capture_output=True, text=True)
    return json.load(open(f'{out}/distributions.json')), json.load(open(f'{out}/_profiles.json'))


class CardLanding(unittest.TestCase):
    """C3: a badge that only moves (the camera) is not a card landing."""

    def test_coordinate_only_move_is_not_a_landing(self):
        with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')) as tmp:
            obs = [
                [C + 200, 'scores', scores('10', '15')],
                [C + 1100, 'scores', scores('10', '15', px=760)],  # the camera moves the badge
                [C + 1500, 'scores', scores('10', '20', px=760)],  # the hit's card lands
            ]
            d = session(tmp, 's1', obs, [{'round': 1, 'deal': C, 'decisions': [{'t': C + 1000, 'a': 'hit'}], 'bettingAgain': C + 9000}])
            [r] = analyse(d)
            self.assertEqual(r['decision_beats'][0]['score_change'], 500)
            dists, _ = freeze(tmp, d)
            self.assertEqual(dists['wide|Decision response|card_landed|hit|dom']['median'], 500)


class DealerBaseline(unittest.TestCase):
    """C4: the dealer's up card, shown long before resolution, is the baseline, not lost."""

    def run_case(self, draws):
        with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')) as tmp:
            obs = [[C + 500, 'scores', scores('10', '18')]]  # stationary since +500
            for t, v in [(2000, '17'), *draws]:
                obs.append([C + t, 'scores', scores(v, '18')])
            d = session(tmp, 's1', obs, [{'round': 1, 'deal': C, 'decisions': [], 'bettingAgain': C + 9000}], [resolved(C + 1700)])
            [r] = analyse(d)
            dc = r['dealer_score_changes_from_resolved']
            self.assertEqual(dc[0][:2], [-1200, '10'])
            self.assertEqual(dc[0][2:], ['baseline'])
            dists, _ = freeze(tmp, d)
            return dists

    def test_no_draw(self):
        dists = self.run_case([])
        self.assertEqual(dists['wide|Dealer play|hole_card_revealed|all|dom']['median'], 300)
        self.assertNotIn('wide|Dealer play|dealer_draw_interval|all|dom', dists)

    def test_one_draw(self):
        dists = self.run_case([(2500, '20')])
        self.assertEqual(dists['wide|Dealer play|hole_card_revealed|all|dom']['median'], 300)
        self.assertEqual(dists['wide|Dealer play|dealer_draw_interval|all|dom']['median'], 500)

    def test_several_draws(self):
        dists = self.run_case([(2500, '13'), (3100, '16'), (3500, '19')])
        self.assertEqual(dists['wide|Dealer play|hole_card_revealed|all|dom']['median'], 300)
        d = dists['wide|Dealer play|dealer_draw_interval|all|dom']
        self.assertEqual((d['n'], d['min'], d['max']), (3, 400, 600))
        self.assertEqual(dists['wide|Dealer play|last_dealer_card|all|dom']['median'], 1800)


class TimedOutRound(unittest.TestCase):
    """C5: a round that timed out carries `error` and counts nowhere."""

    def test_failed_round_is_excluded(self):
        with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')) as tmp:
            obs = [[C + 200, 'scores', scores('10', '15')], [C + 1500, 'scores', scores('10', '20')]]
            rounds = [
                {'round': 1, 'deal': C, 'decisions': [{'t': C + 1000, 'a': 'hit'}], 'bettingAgain': C + 9000},
                {'round': 2, 'deal': C + 20000, 'decisions': [{'t': C + 21000, 'a': 'hit'}], 'error': 'betting did not reopen'},
            ]
            d = session(tmp, 's1', obs, rounds)
            self.assertEqual([r['round'] for r in analyse(d)], [1])
            _, prof = freeze(tmp, d)
            self.assertEqual(prof['profiles_normal']['wide']['rounds'], 1)


class ShoeOrigin(unittest.TestCase):
    """C6: card flights start at the shoe's card mouth as the retained client places it."""

    def test_recovered_transform(self):
        proj = os.environ.get('BJ_REA_PROJECTION', os.path.expanduser('~/.cache/edge-bj-rea/projection.json'))
        if not os.path.exists(proj):
            self.skipTest(f'no retained projection at {proj}')
        with tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')) as tmp:
            subprocess.run([sys.executable, '-I', os.path.join(HERE, 'derive.py'), proj, tmp], check=True, capture_output=True)
            a = json.load(open(f'{tmp}/cadence-bands.json'))['card_flight_assumption']
            # setupShoeTask (offset 757623): cardshoe (0.6, 0.933, 0.335), yaw -0.2, scale 0.87;
            # cardshoe_inside (-0.173, 0.046, 0) scale (0.975, 0.93, 0.93); card_ontable_position
            # (-0.065, -0.038, 0), a child of cardshoe_inside in desktop.cardshoe.2ff10ce4.babylon.
            # Worked by hand: inside + S_inside*ontable = (-0.236375, 0.01066, 0); *0.87 and yaw -0.2
            # -> (-0.201547, 0.009274, -0.040855); + shoe = (0.398453, 0.942274, 0.294145).
            for got, want in zip(a['shoe_world_m'], [0.398453, 0.942274, 0.294145]):
                self.assertAlmostEqual(got, want, places=5)
            self.assertIn('setupShoeTask', a['source'])


if __name__ == '__main__':
    unittest.main()
