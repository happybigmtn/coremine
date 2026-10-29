"""check_cadence.check (GW-R1): bands frozen from face detections that do not reconcile with the card count, or with
a last face after the result, are rejected, and so is a negative duration row the beat order forbids."""
import copy, json, os, sys, unittest
TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, TOOLS)
import aggregate, check_cadence  # noqa: E402
from test_aggregate import rnd, row  # noqa: E402

BASE = os.path.join(TOOLS, '..')


class Check(unittest.TestCase):
    def setUp(self):
        self.rows = [rnd(1, [7000, 7600, 8200, 9000], 9100), rnd(2, [7050, 7650, 8250, 9050], 9300),
                     rnd(3, [7000, 7600, 8200, 8800, 9500], 9300)]
        _, self.cad = aggregate.freeze(self.rows)

    def failures(self, cad=None, rows=None):
        return check_cadence.check(cad or self.cad, rows or self.rows)

    def test_bands_frozen_from_reconciled_rounds_pass(self):
        self.assertEqual(self.failures(), [])

    def test_an_extra_detection_frozen_into_the_bands_is_rejected(self):
        rows = copy.deepcopy(self.rows); rows[0]['video']['faces'].insert(2, 7900)
        bad = '\n'.join(self.failures(rows=rows))
        self.assertIn('desktop-x round 1', bad); self.assertIn('5 detections for 4 cards', bad)
        self.assertIn('face_last_to_result/plain_win', bad)

    def test_a_missing_detection_frozen_into_the_bands_is_rejected(self):
        rows = copy.deepcopy(self.rows); rows[1]['video']['faces'].pop(1)
        self.assertIn('3 detections for 4 cards', '\n'.join(self.failures(rows=rows)))

    def test_a_last_face_after_the_result_frozen_into_the_bands_is_rejected(self):
        rows = copy.deepcopy(self.rows); rows[1]['dom']['result'] = 9000
        self.assertIn('last face 50 ms after the result', '\n'.join(self.failures(rows=rows)))

    def test_a_negative_duration_row_is_rejected(self):
        cad = copy.deepcopy(self.cad)
        r = row(cad, 'face_last_to_result', 'plain_win'); r['observed'].update(min=-294, p10=-294)
        self.assertIn("('face_last_to_result', 'plain_win'): negative duration -294", '\n'.join(self.failures(cad=cad)))

    def test_a_signed_lead_may_be_negative_but_a_reveal_order_row_may_not_be_signed(self):
        cad = copy.deepcopy(self.cad)
        cad['devices']['desktop']['beats'].append({'cue': 'Camera to table', 'beat': 'cam_to_table_after_credit', 'branch': 'all',
            'anchor': 'duration', 'kind': 'video', 'tolerance_ms': 100, 'signed': 'cross-source lead',
            'observed': {'n': 2, 'min': -406, 'p10': -406, 'median': 0, 'p90': 50, 'max': 50}})
        self.assertEqual(self.failures(cad=cad), [])
        r = row(cad, 'face_last_to_result', 'plain_win'); r['signed'] = 'no'; r['observed'].update(min=-5, p10=-5)
        self.assertIn('negative duration -5', '\n'.join(self.failures(cad=cad)))

    def test_the_committed_bands_and_rounds_pass(self):
        cad = json.load(open(os.path.join(BASE, 'cadence-bands.json')))
        rows = [json.loads(l) for l in open(os.path.join(BASE, 'rounds.jsonl')) if l.strip()]
        self.assertEqual(check_cadence.check(cad, rows), [])


if __name__ == '__main__':
    unittest.main()
