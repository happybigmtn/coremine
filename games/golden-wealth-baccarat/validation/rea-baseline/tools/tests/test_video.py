"""video.py end to end on a synthetic pixel-signal session (GW-R1): every detection is kept as evidence and the
round says whether it reconciles with the server's card count."""
import json, os, subprocess, sys, tempfile, unittest
TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
COMMIT = 1_000_000


def session(dirpath, rises, cards_dealt, result):
    """One round: a 40 ms frame stream with a step in the near-white fraction at each time in `rises`."""
    os.makedirs(os.path.join(dirpath, 'raw', 's'))
    rows = []
    for t in range(-1500, result + 6000 + 2500, 40):
        white = 0.01 + 0.004 * sum(1 for r in rises if t >= r)
        rows.append([COMMIT + t, 0.0, 0.0, white])
    json.dump({'rows': rows}, open(os.path.join(dirpath, 'raw', 's', 'signals.json'), 'w'))
    rj = os.path.join(dirpath, 'rounds.jsonl')
    with open(rj, 'w') as f:
        f.write(json.dumps({'session': 's', 'round': 1, 'commit_epoch': COMMIT, 'cards_dealt': cards_dealt,
                            'beats': {'result': result}}) + '\n')
    out = subprocess.run([sys.executable, '-I', os.path.join(TOOLS, 'video.py'), os.path.join(dirpath, 'raw'), rj],
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out.splitlines()[0])


class Video(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(dir=os.environ.get('TMPDIR')); self.addCleanup(self.tmp.cleanup)

    def test_one_rise_per_card_before_the_result_reconciles(self):
        v = session(self.tmp.name, [5000, 5600, 6200, 6800], 4, 7400)
        self.assertEqual(len(v['faces']), 4)
        self.assertEqual(v['face_reconcile'], {'resolved': True})

    def test_a_rise_after_the_result_is_kept_but_unresolved(self):
        v = session(self.tmp.name, [5000, 5600, 6200, 6800, 7700], 4, 7400)
        self.assertEqual(len(v['faces']), 5)
        self.assertEqual(v['face_reconcile'], {'resolved': False, 'reason': '5 detections for 4 cards dealt'})


if __name__ == '__main__':
    unittest.main()
