"""Regression checks for the Dragon Tiger REA analysis tools (DT-19).

Run with the analysis venv (tools/requirements.txt): python -m unittest discover -s tools -p 'test_*.py'
Synthetic sessions only: no capture is needed.
"""
import json, os, shutil, subprocess, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(__file__))
import aggregate, analyse  # noqa: E402

HERE = os.path.dirname(__file__)


def session(tmp, rounds, cues, log=(), device='desktop', name='desktop-test-c1'):
    d = os.path.join(tmp, name)
    os.makedirs(d)
    json.dump({'device': device, 'obsLog': [list(x) for x in log], 'rounds': rounds}, open(f'{d}/session.json', 'w'))
    json.dump({'cues': [[t, c, 0] for t, c in cues]}, open(f'{d}/audio-cues.json', 'w'))
    return d


def complete(c, lat=100):
    """A bet hand's full cue list from DEAL input c: tap, then Dragon slide/flip, then Tiger slide/flip."""
    return [(c + lat, 'tap(dealNow)'), (c + 400, 'slideCardFromShoe'), (c + 850, 'cardFlip'),
            (c + 1300, 'slideCardFromShoe'), (c + 1650, 'cardFlip')]


class DealStartAnchor(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix='dt19-')

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def test_a_lone_slide_and_flip_is_not_a_dragon_anchor(self):
        # Round 1 lost both of one card's cues: one slide and one flip remain, so which card they
        # belong to is unknown. Round 2 is complete.
        c1, c2 = 1_000, 30_000
        cues = [(c1 + 100, 'tap(dealNow)'), (c1 + 1500, 'slideCardFromShoe'), (c1 + 1800, 'cardFlip')] + complete(c2)
        d = session(self.tmp, [{'round': 1, 'deal': c1}, {'round': 2, 'deal': c2}], cues)
        r1, r2 = analyse.analyse(d)
        self.assertIsNone(r1['deal_start'])
        self.assertTrue(r1['deal_start_source'].startswith('excluded'), r1['deal_start_source'])
        self.assertNotIn('from_deal_start', r1)
        for k in ('slide_dragon', 'flip_dragon', 'slide_tiger', 'flip_tiger'):
            self.assertIsNone(r1['audio'][k], k)
        self.assertEqual(r1['card_cues_detected'], {'slides': [1400.0], 'flips': [1700.0]})
        self.assertEqual(r2['deal_start'], 300.0)
        self.assertEqual([r2['audio'][k] for k in ('slide_dragon', 'flip_dragon', 'slide_tiger', 'flip_tiger')],
                         [300.0, 750.0, 1200.0, 1550.0])
        self.assertEqual(r2['tools_version'], analyse.TOOLS_VERSION)

    def test_a_free_hand_needs_both_slides(self):
        c1, c2 = 1_000, 10_000
        cues = [(c1 + 50, 'clickUIButton'), (c1 + 300, 'slideCardFromShoe'),
                (c2 + 50, 'clickUIButton'), (c2 + 300, 'slideCardFromShoe'), (c2 + 650, 'slideCardFromShoe')]
        d = session(self.tmp, [{'round': 1, 'deal': c1}, {'round': 2, 'deal': c2}], cues, name='desktop-free-c1')
        r1, r2 = analyse.analyse(d, free=True)
        self.assertIsNone(r1['deal_start'])
        self.assertIsNone(r1['audio']['slide_dragon'])
        self.assertEqual((r2['deal_start'], r2['audio']['slide_tiger']), (250.0, 600.0))

    def test_a_free_hands_window_runs_to_the_next_input(self):
        # Free hands have no REBET preparation: the HUD return just before the next input is kept.
        c1, c2 = 1_000, 6_000
        log = [(c1 + 10, 'op:spin-button', '0.00'), (c1 + 900, 'op:game-result', '1.00'),
               (c2 - 900, 'op:spin-button', '1.00')]
        cues = [(c1 + 50, 'clickUIButton'), (c1 + 300, 'slideCardFromShoe'), (c1 + 650, 'slideCardFromShoe'),
                (c2 + 50, 'clickUIButton'), (c2 + 300, 'slideCardFromShoe'), (c2 + 650, 'slideCardFromShoe')]
        d = session(self.tmp, [{'round': 1, 'deal': c1}, {'round': 2, 'deal': c2}], cues, log, name='desktop-free-c1')
        r1, _ = analyse.analyse(d, free=True)
        self.assertEqual(r1['dom']['hud_in_end'], 4100.0)


class CommittedRounds(unittest.TestCase):
    """Re-anchoring a committed round record applies the same admission rule without the capture."""

    def record(self, audio, free=False):
        return {'free': free, 'deal_start': audio['slide_dragon'], 'deal_start_source': 'audio slide_dragon (latency-corrected)',
                'dom': {'hud_out_start': 10.0, 'result_tile': 2500.0}, 'audio': dict(audio),
                'video': {'cam_in_start': 1100.0}, 'from_deal_start': {'result_tile': 0.0}, 'from_cam_in_start': {'slide_dragon': 0.0}}

    def test_an_incomplete_committed_round_loses_its_anchor_and_keeps_its_other_beats(self):
        r = analyse.reanchor(self.record({'slide_dragon': 1441.8, 'flip_dragon': 1736.8, 'slide_tiger': None, 'flip_tiger': None, 'voice': 2400.0}))
        self.assertIsNone(r['deal_start'])
        self.assertTrue(r['deal_start_source'].startswith('excluded'))
        self.assertNotIn('from_deal_start', r)
        self.assertIsNone(r['audio']['slide_dragon'])
        self.assertEqual(r['card_cues_detected'], {'slides': [1441.8], 'flips': [1736.8]})
        self.assertEqual((r['audio']['voice'], r['dom']['result_tile'], r['video']['cam_in_start']), (2400.0, 2500.0, 1100.0))
        self.assertIsNone(r['from_cam_in_start']['slide_dragon'])

    def test_a_complete_committed_round_is_unchanged_but_for_the_tool_version(self):
        rec = self.record({'slide_dragon': 476.9, 'flip_dragon': 921.9, 'slide_tiger': 1266.9, 'flip_tiger': 1586.9})
        r = analyse.reanchor(json.loads(json.dumps(rec)))
        self.assertEqual(r['tools_version'], analyse.TOOLS_VERSION)
        del r['tools_version']
        self.assertEqual(r, rec)


class Durations(unittest.TestCase):
    def test_durations_need_no_deal_anchor(self):
        # A phone round: no audio anchor, but both HUD-out endpoints and the camera flight.
        r = {'profile': 'portrait', 'free': False, 'session': 's', 'round': 1, 'audio_latency_ms': None, 'outcome': 'dragon',
             'deal_start': None, 'dom': {'hud_out_start': 20.0, 'hud_out_end': 220.0}, 'audio': {},
             'video': {'cam_in_start': 1100.0, 'cam_in_end': 1800.0}}
        profiles, _ = aggregate.bands([r])
        rows = {b['beat']: b for b in profiles['portrait']['beats'] if b['anchor'] == 'duration'}
        self.assertEqual(rows['hud_out_duration']['observed']['median'], 200.0)
        self.assertEqual(rows['cam_in_duration_visible']['observed']['median'], 700.0)


class ObservedResultText(unittest.TestCase):
    NODE = shutil.which('node') or os.path.expanduser('~/.local/node/bin/node')

    @unittest.skipUnless(os.path.exists(NODE), 'node not found')
    def test_result_text_keeps_its_spaces_and_classifies(self):
        script = (
            "globalThis.window = globalThis; globalThis.requestAnimationFrame = () => 0; globalThis.cancelAnimationFrame = () => {};"
            "globalThis.document = {querySelector: () => null, querySelectorAll: () => []}; globalThis.innerWidth = 1; globalThis.innerHeight = 1;"
            f"eval(require('fs').readFileSync({json.dumps(os.path.join(HERE, 'observer.js'))}, 'utf8'));"
            "const t = window.__dtrea.clean;"
            "console.log(JSON.stringify(['⁦DRAGON⁩ YOU WIN $2', 'TIGER\\nYOU WIN', 'TIE  $8', 'SUITED TIE $50'].map(t)));")
        out = json.loads(subprocess.run([self.NODE, '-e', script], capture_output=True, text=True, check=True).stdout)
        self.assertEqual(out, ['DRAGON YOU WIN $2', 'TIGER YOU WIN', 'TIE $8', 'SUITED TIE $50'])
        self.assertEqual([aggregate.outcome({'result_text': t}) for t in out], ['dragon', 'tiger', 'tie', 'suited_tie'])


if __name__ == '__main__':
    unittest.main()
