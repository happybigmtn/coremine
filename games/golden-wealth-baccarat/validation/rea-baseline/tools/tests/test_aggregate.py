"""aggregate.freeze (GW-R1): the face rows come from reconciled rounds only, and every round whose detections do
not reconcile is listed with its reason. Synthetic desktop rounds, plus the committed rounds.jsonl."""
import json, os, sys, unittest
TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, TOOLS)
import aggregate  # noqa: E402

ROUNDS = os.path.join(TOOLS, '..', 'rounds.jsonl')


def rnd(n, faces, result, cards=4, outcome='plain_win'):
    return {'session': 'desktop-x', 'round': n, 'device_key': 'desktop', 'outcome': outcome, 'cards_dealt': cards,
            'dom': {'result': result}, 'video': {'faces': faces}}


def row(cad, beat, branch, dev='desktop'):
    return next((r for r in cad['devices'][dev]['beats'] if r['beat'] == beat and r['branch'] == branch), None)


class Freeze(unittest.TestCase):
    def setUp(self):
        self.rows = [
            rnd(1, [7000, 7600, 8200, 9000], 9100),          # resolved: 100 ms to the result
            rnd(2, [7000, 7600, 8200, 8800, 9500], 9300),    # five detections for four cards
            rnd(3, [7100, 7700, 8300, 9400], 9300),          # last face 100 ms after the result
        ]
        _, self.cad = aggregate.freeze(self.rows)

    def test_face_rows_freeze_only_the_reconciled_round(self):
        last = row(self.cad, 'face_last_to_result', 'plain_win')
        self.assertEqual(last['observed']['n'], 1)
        self.assertEqual(last['observed']['min'], 100)
        self.assertEqual(row(self.cad, 'face_1', 'all')['observed']['n'], 1)
        self.assertEqual(row(self.cad, 'face_4', 'cards_4')['observed']['max'], 9000)

    def test_unresolved_rounds_are_listed_with_their_reasons(self):
        f = self.cad['devices']['desktop']['face_detections']
        self.assertEqual(f['resolved'], 1)
        self.assertEqual([(u['session'], u['round'], u['reason']) for u in f['unresolved']], [
            ('desktop-x', 2, '5 detections for 4 cards dealt'),
            ('desktop-x', 3, 'last face 100 ms after the result'),
        ])

    def test_the_committed_rounds_freeze_no_negative_last_face_to_result(self):
        rows = [json.loads(l) for l in open(ROUNDS) if l.strip()]
        _, cad = aggregate.freeze(rows)
        for dev, b in cad['devices'].items():
            for r in b['beats']:
                if r['beat'] == 'face_last_to_result':
                    self.assertGreater(r['observed']['min'], 0, f'{dev} {r["branch"]}')


if __name__ == '__main__':
    unittest.main()
