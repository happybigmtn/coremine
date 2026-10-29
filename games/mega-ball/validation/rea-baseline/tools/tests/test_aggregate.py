"""MB-26 (codex-0bc5e6b4 NB1): the credit timing's frame-rate fit pairs each round's credit delay
with that round's own frame rate, when wins and losses alternate."""
import importlib, os, sys, tempfile, unittest

TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class Beats(dict):
    def __missing__(self, key):
        return None


def load_aggregate():
    raw, out = tempfile.mkdtemp(), tempfile.mkdtemp()
    argv = sys.argv
    sys.argv = ['aggregate.py', raw, out]
    sys.path.insert(0, TOOLS)
    try:
        sys.modules.pop('aggregate', None)
        return importlib.import_module('aggregate')
    finally:
        sys.argv = argv


def rnd(i, frame, win):
    b = Beats(ball_1=1000.0, ball_20=11000.0, mega_last_number=20000.0, mega_ball_number_1=20000.0)
    if win:
        # credit lands 1670 ms after the number at 16.7 ms frames and stretches 50 ms per frame ms
        b['balance_settled'] = 20000.0 + 1670 + 50 * (frame - 16.7)
    return {'round': i, 'beats': b, 'camera': {}, 'frame_ms': {'p50': frame}, 'ws_start_sent': None, 'ws_game_result': None}


class CreditFit(unittest.TestCase):
    def test_alternating_wins_and_losses_fit_each_round_to_its_own_frame_rate(self):
        agg = load_aggregate()
        frames = [16.7, 30, 20, 40, 25, 50, 33, 60, 18, 45, 28, 55]
        rounds = [rnd(i, f, i % 2 == 0) for i, f in enumerate(frames)]
        rows, _ = agg.beat_rows(rounds, 'normal')
        credit = next(r for r in rows if r['beat'] == 'balance_settled_after_mega_number')
        self.assertEqual(credit['observed']['n'], 6)
        self.assertEqual(credit['frame_rate_fit']['at_16_7ms_frames'], 1670.0)
        self.assertEqual(credit['frame_rate_fit']['slope_ms_per_frame_ms'], 50.0)


if __name__ == '__main__':
    unittest.main()
