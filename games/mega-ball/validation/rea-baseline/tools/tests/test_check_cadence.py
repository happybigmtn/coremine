"""MB-26 (codex-0bc5e6b4 B2, codex-a07e6702 NB1): check_cadence.py compares every measured
configured or derived beat with its band, not only the ball intervals.
Run: python3 -m unittest discover -s tools/tests   (from rea-baseline/)"""
import copy, json, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS = os.path.dirname(HERE)
BANDS = os.path.join(TOOLS, '..', 'cadence-bands.json')


def observed(ms):
    return {'n': 8, 'min': ms, 'p10': ms, 'median': ms, 'p90': ms, 'max': ms, 'mean': ms, 'sd': 0.0}


def run(mutate):
    c = json.load(open(BANDS))
    mutate(c)
    with tempfile.NamedTemporaryFile('w', suffix='.json', delete=False) as f:
        json.dump(c, f)
    try:
        p = subprocess.run([sys.executable, '-I', os.path.join(TOOLS, 'check_cadence.py'), f.name], capture_output=True, text=True)
    finally:
        os.unlink(f.name)
    return p.returncode, p.stdout


def set_observed(speed, beat, ms, extra=None):
    def m(c):
        row = next(b for b in c['profiles'][speed]['beats'] if b['beat'] == beat)
        row['observed'] = observed(ms)
        if extra:
            row.update(extra)
    return m


class CheckCadence(unittest.TestCase):
    def test_the_committed_bands_pass(self):
        code, out = run(lambda c: None)
        self.assertEqual(code, 0, out)

    def test_in_band_measurements_pass(self):
        def m(c):
            for speed in ('normal', 'fast'):
                for row in c['profiles'][speed]['beats']:
                    if row['source'] == 'configured':
                        row['observed'] = observed(row['configured_ms'] + 30)
                    elif row['source'] == 'derived':
                        row['observed'] = observed(row['derived_ms']['hi'] + 30)
        code, out = run(m)
        self.assertEqual(code, 0, out)

    def test_a_configured_beat_out_of_band_fails(self):
        code, out = run(set_observed('normal', 'bets_reopen_after_result', 60000))
        self.assertEqual(code, 1, out)
        self.assertIn('normal/bets_reopen_after_result', out)

    def test_a_derived_beat_out_of_band_fails(self):
        for beat in ('counter_run', 'result_tile_in_after_mega_number'):
            code, out = run(set_observed('normal', beat, 60000))
            self.assertEqual(code, 1, out)
            self.assertIn(f'normal/{beat}', out)

    def test_the_reel_spin_and_a_camera_duration_out_of_band_fail(self):
        for beat in ('reel_spin', 'camera_draw_duration'):
            code, out = run(set_observed('normal', beat, 60000))
            self.assertEqual(code, 1, out)
            self.assertIn(f'normal/{beat}', out)

    def test_a_recorded_gap_is_reported_not_failed(self):
        code, out = run(set_observed('normal', 'counter_run', 3400, {'gap': {'ms': 500, 'note': 'test'}}))
        self.assertEqual(code, 0, out)
        self.assertIn('GAP normal/counter_run', out)


if __name__ == '__main__':
    unittest.main()
