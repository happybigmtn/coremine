"""MB-26 (codex-a07e6702 B2): a session whose requested rate was not confirmed never enters that
rate's profile: aggregate.py over one confirmed Normal session and one Fast session whose read-back
showed Normal (new and legacy session.json shapes)."""
import json, os, subprocess, sys, tempfile, unittest

TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
T0 = 1_800_000_000_000


def session(speed, **extra):
    obs = [[T0 + 1000 + 300 * k, 'drawn', k] for k in range(1, 21)]
    return {'device': 'desktop', 'speed': speed, 'N': 1, 'bundles': ['1'], 'inputs': [],
            'rounds': [{'round': 1, 'speed': speed, 'device': 'desktop', 'bundle': 1, 'buy': T0 - 2000, 'play': T0}],
            'obsLog': obs, 'frameTimes': [], 'wsLog': [], **extra}


def aggregate(sessions):
    raw, out = tempfile.mkdtemp(), tempfile.mkdtemp()
    for name, s in sessions.items():
        os.makedirs(os.path.join(raw, name))
        json.dump(s, open(os.path.join(raw, name, 'session.json'), 'w'))
    p = subprocess.run([sys.executable, '-I', os.path.join(TOOLS, 'aggregate.py'), raw, out], capture_output=True, text=True)
    return p, json.load(open(os.path.join(out, 'cadence-bands.json')))


class SpeedConfirmation(unittest.TestCase):
    def test_an_unconfirmed_fast_session_is_excluded(self):
        p, cad = aggregate({
            'desktop-normal-c1': session('normal', speedConfirmed=True, speedSeen=['normal']),
            'desktop-fast-c1': session('fast', speedConfirmed=False, speedSeen=['normal']),
        })
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertIn('normal', cad['profiles'])
        self.assertNotIn('fast', cad['profiles'])
        self.assertIn('desktop-fast-c1', p.stdout)

    def test_a_legacy_session_is_judged_by_its_speed_set_note(self):
        legacy_bad = session('fast', inputs=[{'t': T0 - 5000, 'label': 'speed-set', 'speed': 'fast', 'speedIcon': 'speed-icon-normal|'}])
        legacy_ok = session('normal', inputs=[{'t': T0 - 5000, 'label': 'speed-set', 'speed': 'normal', 'speedIcon': 'speed-icon-normal|'}])
        p, cad = aggregate({'desktop-fast-c1': legacy_bad, 'desktop-normal-c1': legacy_ok})
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertEqual(sorted(cad['profiles']), ['normal'])


if __name__ == '__main__':
    unittest.main()
