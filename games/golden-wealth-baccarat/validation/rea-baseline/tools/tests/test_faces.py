"""Face reconciliation (GW-R1): a round's pixel face detections are frozen only when they match the server's card
count and the reveal order (every face before the result). Synthetic rounds; run with
  python3 -I -m unittest discover -s tools/tests"""
import os, sys, unittest
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import faces  # noqa: E402


class Reconcile(unittest.TestCase):
    def test_one_detection_per_card_in_order_before_the_result_resolves(self):
        got = faces.reconcile([7500, 8100, 8800, 9400, 10000], cards_dealt=5, result=10300)
        self.assertEqual(got, {'resolved': True, 'faces': [7500, 8100, 8800, 9400, 10000]})

    def test_an_extra_detection_is_unresolved(self):
        # rounds.jsonl:7 as captured: six cards, seven detections
        got = faces.reconcile([7529, 7996, 8595, 9103, 9926, 10518, 11261], cards_dealt=6, result=11342)
        self.assertFalse(got['resolved'])
        self.assertIn('7 detections for 6 cards', got['reason'])
        self.assertNotIn('faces', got)

    def test_a_missing_detection_is_unresolved(self):
        got = faces.reconcile([7689, 8408, 9482], cards_dealt=4, result=9624)
        self.assertFalse(got['resolved'])
        self.assertIn('3 detections for 4 cards', got['reason'])

    def test_a_last_face_after_the_result_is_unresolved(self):
        # rounds.jsonl:46 as captured: the "last face" 294 ms after the result
        got = faces.reconcile([8522, 9017, 9576, 10589], cards_dealt=4, result=10295)
        self.assertFalse(got['resolved'])
        self.assertIn('294 ms after the result', got['reason'])

    def test_a_face_at_the_result_is_unresolved(self):
        self.assertFalse(faces.reconcile([7000, 7600, 8200, 9000], cards_dealt=4, result=9000)['resolved'])

    def test_detections_out_of_order_are_unresolved(self):
        got = faces.reconcile([7000, 8200, 7600, 9000], cards_dealt=4, result=9500)
        self.assertFalse(got['resolved'])
        self.assertIn('order', got['reason'])

    def test_no_signal_is_unresolved(self):
        self.assertEqual(faces.reconcile(None, cards_dealt=4, result=9500),
                         {'resolved': False, 'reason': 'no pixel face signal for this round'})

    def test_no_result_is_unresolved(self):
        self.assertFalse(faces.reconcile([7000, 7600, 8200, 9000], cards_dealt=4, result=None)['resolved'])

    def test_resolved_faces_reads_a_round_record(self):
        rec = {'cards_dealt': 4, 'dom': {'result': 9500}, 'video': {'faces': [7000, 7600, 8200, 9000]}}
        self.assertEqual(faces.resolved_faces(rec), [7000, 7600, 8200, 9000])
        rec['video']['faces'].append(9600)
        self.assertIsNone(faces.resolved_faces(rec))


if __name__ == '__main__':
    unittest.main()
