"""python3 -m unittest test_analyse (from tools/; needs numpy) -- the flip-cue association and the stable-state
detector (Codex reviews of cbe88eec and be31aa13)."""
import unittest
import numpy as np
import analyse as A


class FlipCue(unittest.TestCase):
    def test_a_classified_flip_wins_over_a_slide_nearer_the_assumed_lead(self):
        face = 10000.0
        cues = {'cards_slideCardFromShoe': [[face - 230, 0.9]], 'cards_cardFlip': [[face - 350, 0.9]], 'unlabelled': []}
        self.assertEqual(A.flip_onset(cues, face), face - 350)

    def test_an_unlabelled_onset_is_not_a_flip(self):
        face = 10000.0
        self.assertIsNone(A.flip_onset({'unlabelled': [[face - 230, 0.3]]}, face))

    def test_absent_flip(self):
        self.assertIsNone(A.flip_onset({'cards_cardFlip': []}, 10000.0))

    def test_nearest_preceding_flip_without_steering(self):
        face = 10000.0
        self.assertEqual(A.flip_onset({'cards_cardFlip': [[face - 420, 0.9], [face - 120, 0.9]]}, face), face - 120)


def samples(slot, dt, n, back=True):
    # columns: t, slot, card presence (>= 60 present), back score (> 45 back, < 40 face)
    return np.array([[i * dt, slot, 100, 50 if back else 30] for i in range(n)], float)


class StableState(unittest.TestCase):
    def test_smooth_60_fps_capture_is_detected(self):
        A_ = samples(1, 1000 / 60, 61)
        self.assertAlmostEqual(A.card_states(A_, 0, 2000)['P1']['back'], 0.0)

    def test_50_ms_capture_is_detected(self):
        self.assertAlmostEqual(A.card_states(samples(1, 50, 10), 0, 2000)['P1']['back'], 0.0)

    def test_a_short_interruption_restarts_the_run(self):
        s = samples(1, 1000 / 60, 30)
        s[2, 3] = 30  # one face-looking frame inside the backs
        self.assertAlmostEqual(A.card_states(s, 0, 2000)['P1']['back'], s[3, 0])


if __name__ == '__main__':
    unittest.main()
