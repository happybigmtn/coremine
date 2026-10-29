#!/usr/bin/env python3
"""test_analyse.py -- regressions for analyse.py's beats (DC-17; Codex reviews of cc45c663, b346bfc7, e651f6f0, 5e359151).

The observer logs a key only when its value changes, so a win message that stays visible
unchanged writes nothing until it disappears. Run: python3 -I tools/test_analyse.py
"""
import json, os, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from analyse import analyse  # noqa: E402

COMMIT = 1000.0


def session(log, inputs=()):
    """A one-round session committed at 1,000 ms whose observer wrote `log`."""
    d = tempfile.mkdtemp(prefix='dc-analyse-')
    json.dump({
        'speed': 'normal', 'device': 'desktop',
        'inputs': [{'t': t, 'label': label} for t, label in inputs],
        'rounds': [{'round': 1, 'spin': COMMIT, 'want': '01'}],
        'obsLog': [[t, k, v] for t, k, v in log],
    }, open(os.path.join(d, 'session.json'), 'w'))
    return d


def stopped(extra):
    """A number stop at 6,000 ms, then `extra` observer records."""
    return [
        (COMMIT - 50, 'recent', '2 1 5 10'),
        (COMMIT + 10, 'spin', 'QUICK SPIN'),
        (6000.0, 'recent', '1 2 1 5'),
    ] + extra


class WinMessage(unittest.TestCase):
    def test_a_stable_message_lasts_until_it_disappears(self):
        hot = 'winning-message=YOU WIN'
        d = session(stopped([
            (6300.0, 'hot', hot),
            (9700.0, 'hot', 'spin-button=REBET'),
        ]))
        [b] = analyse(d)
        self.assertEqual(b['win_on'], 5300.0)
        self.assertEqual(b['win_off'], 8700.0)
        self.assertEqual(b['win_off'] - b['win_on'], 3400.0)
        self.assertFalse(b['win_off_incomplete'])

    def test_a_fade_in_does_not_end_the_message(self):
        d = session(stopped([
            (8300.0, 'hot', 'winning-message=YOU WIN @0.4'),
            (8500.0, 'hot', 'winning-message=YOU WIN @1.0'),
            (11300.0, 'hot', None),
        ]))
        [b] = analyse(d)
        self.assertEqual((b['win_on'], b['win_off']), (7300.0, 10300.0))

    def test_a_message_never_seen_to_leave_has_no_end(self):
        d = session(stopped([(6300.0, 'hot', 'winning-message=YOU WIN')]))
        [b] = analyse(d)
        self.assertEqual(b['win_on'], 5300.0)
        self.assertIsNone(b['win_off'])
        self.assertTrue(b['win_off_incomplete'])


if __name__ == '__main__':
    unittest.main()
