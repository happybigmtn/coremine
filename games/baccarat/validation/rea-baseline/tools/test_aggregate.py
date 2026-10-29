"""python3 -m unittest test_aggregate (from tools/; needs numpy) -- regression checks for the card-detection gate,
the DOM sampling uncertainty and the withdrawn flip-sound rows, on the committed rounds."""
import json, os, unittest
import aggregate as A

HERE = os.path.dirname(os.path.abspath(__file__))
ROUNDS = [json.loads(l) for l in open(os.path.join(HERE, '..', 'rounds.jsonl'))]


def line(n):
    return json.loads(json.dumps(ROUNDS[n - 1]))


class CardGate(unittest.TestCase):
    def rejected(self, n):
        _, bad = A.validate_cards(line(n))
        return {q['beat'] for q in bad}

    def test_face_after_the_banner(self):
        self.assertEqual(self.rejected(2), {'card_P1_face'})
        self.assertEqual(self.rejected(38), {'card_B1_face'})

    def test_back_of_a_card_not_dealt(self):
        self.assertEqual(self.rejected(5), {'card_B3_back'})
        self.assertEqual(self.rejected(6), {'card_B3_back'})

    def test_out_of_order(self):
        self.assertEqual(self.rejected(9), {'card_B3_back'})
        self.assertEqual(self.rejected(27), {'card_B1_face'})
        self.assertEqual(self.rejected(28), {'card_P2_face'})

    def test_clean_round_untouched(self):
        self.assertEqual(self.rejected(1), set())

    def test_rejected_endpoints_never_reach_a_band(self):
        dist, bands = A.aggregate([json.loads(json.dumps(o)) for o in ROUNDS])
        for q in dist['quarantined']:
            for b in bands:
                if b['beat'] == q['beat'] and b['anchor'] == 'commit' and b['device'] == q['device'] and b['mode'] == q['mode']:
                    self.assertNotEqual(b['min'], q['ms'], (b, q)); self.assertNotEqual(b['max'], q['ms'], (b, q))
        p1 = next(b for b in bands if (b['device'], b['mode'], b['beat'], b['anchor'], b['branch']) == ('desktop', 'paid', 'card_P1_face', 'commit', 'all'))
        self.assertLess(p1['max'], 4837.8)


class Sampling(unittest.TestCase):
    def setUp(self):
        self.dist, self.bands = A.aggregate([json.loads(json.dumps(o)) for o in ROUNDS])

    def test_coarse_dom_rows_carry_and_apply_uncertainty(self):
        b = next(b for b in self.bands if (b['device'], b['mode'], b['beat'], b['anchor'], b['branch']) == ('desktop', 'paid', 'winner_in', 'commit', 'all'))
        self.assertGreater(b['sampling_uncertainty_ms'], 100)
        # the banner is seen late, never early: only the lower bound widens
        self.assertLess(b['band_ms'][0], b['min'] - 50)
        self.assertGreaterEqual(b['band_ms'][0], round(b['min'] - 50 - b['sampling_uncertainty_ms'], 1))
        self.assertEqual(b['band_ms'][1], round(b['max'] + 50, 1))

    def test_interval_between_coarse_beats_widens_both_sides(self):
        b = next(b for b in self.bands if (b['device'], b['mode'], b['beat'], b['anchor'], b['branch']) == ('desktop', 'paid', 'winner_hold', 'winner_in', 'all'))
        self.assertLess(b['band_ms'][0], b['min'] - 50); self.assertGreater(b['band_ms'][1], b['max'] + 50)

    def test_free_hidden_hand_is_not_checked_for_membership(self):
        o = line(1); o['cards'] = {}
        self.assertEqual(A.validate_cards(o)[1], [])

    def test_every_frame_dom_rows_do_not(self):
        b = next(b for b in self.bands if (b['device'], b['mode'], b['beat'], b['anchor'], b['branch']) == ('desktop', 'paid', 'balance_changed', 'commit', 'all'))
        self.assertNotIn('sampling_uncertainty_ms', b)

    def test_flip_sound_rows_are_withdrawn(self):
        self.assertFalse([b for b in self.bands if b['beat'].startswith(A.WITHDRAWN)])
        self.assertTrue([r for r in self.dist['rows'] if r['beat'].startswith('flip_sound_lead_') and 'withdrawn' in r])


class LastFace(unittest.TestCase):
    """result_after_last_face is measured only from the decoded hand's final face (B3, else P3, else B2), and is
    omitted when that face was not detected or was quarantined (Codex review of 3179f87e)."""
    def derived(self, o):
        beats, _ = A.validate_cards(o)
        return A.derived(o, beats)

    def test_quarantined_final_face_omits_the_interval(self):
        o = line(10)  # six cards; B3's face, after the banner, is quarantined
        self.assertEqual(A.final_face(o), 'card_B3_face')
        self.assertNotIn(('result_after_last_face', 'last_face'), self.derived(o))
        o = line(18)  # four cards; B2's face, after the banner, is quarantined
        self.assertEqual(A.final_face(o), 'card_B2_face')
        self.assertNotIn(('result_after_last_face', 'last_face'), self.derived(o))

    def test_absent_final_face_omits_the_interval(self):
        o = line(1); last = A.final_face(o)
        del o['beats'][last]
        self.assertNotIn(('result_after_last_face', 'last_face'), self.derived(o))

    def test_hidden_hand_has_no_final_face(self):
        o = line(61)
        self.assertIsNone(A.final_face(o))
        self.assertNotIn(('result_after_last_face', 'last_face'), self.derived(o))

    def test_detected_final_face_is_measured(self):
        o = line(1); last = A.final_face(o)
        d = self.derived(o)
        self.assertEqual(d[('result_after_last_face', 'last_face')], round(o['beats']['winner_in'] - o['beats'][last], 1))

    def test_no_distribution_row_from_another_face(self):
        for n in (10, 18):
            dist, _ = A.aggregate([line(n), line(n)])
            self.assertFalse([r for r in dist['rows'] if r['beat'] == 'result_after_last_face'], n)

class FreeOrder(unittest.TestCase):
    """Free hands are dealt face up P1, B1, P2, B2, P3, B3 (configured.json round_choreography.free)."""
    def free(self, faces):
        o = line(1); o['mode'] = 'free'
        o['beats'] = {k: v for k, v in o['beats'].items() if not k.startswith('card_')}
        o['beats'].update(faces); o['beats']['winner_in'] = 1000.0
        o['cards'] = {'P1': '2H', 'B1': '3H', 'P2': '4H', 'B2': '5H'}
        return o

    def test_visible_free_hand_in_order_keeps_every_face(self):
        o = self.free({'card_P1_face': 100.0, 'card_B1_face': 200.0, 'card_P2_face': 300.0, 'card_B2_face': 400.0})
        beats, bad = A.validate_cards(o)
        self.assertEqual(bad, [])
        self.assertEqual({k for k in beats if k.startswith('card_')}, {'card_P1_face', 'card_B1_face', 'card_P2_face', 'card_B2_face'})
        d = A.derived(o, beats)
        self.assertEqual(d[('result_after_last_face', 'last_face')], 600.0)
        self.assertEqual(d[('card_P2_face_after_B1_face', 'card_B1_face')], 100.0)

    def test_visible_free_hand_in_paid_order_is_quarantined(self):
        o = self.free({'card_P1_face': 100.0, 'card_P2_face': 200.0, 'card_B1_face': 300.0, 'card_B2_face': 400.0})
        self.assertEqual(len(A.validate_cards(o)[1]), 1)


if __name__ == '__main__':
    unittest.main()
