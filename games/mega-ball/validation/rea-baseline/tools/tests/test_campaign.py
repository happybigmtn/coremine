"""MB-26 (codex-0bc5e6b4 NB2): campaign.sh exits nonzero when a launch fails or a round run ends
incomplete, keeps the code-3 retry, and succeeds only when every chunk completed. A fake `node` on
PATH plays launch.mjs and rounds.mjs with scripted exit codes."""
import os, stat, subprocess, tempfile, unittest

TOOLS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FAKE = """#!/bin/bash
# fake node: $1 is the script; exit codes come from FAKE_LAUNCH and the FAKE_ROUNDS queue
case "$1" in
  *launch.mjs) echo launched; exit ${FAKE_LAUNCH:-0} ;;
  *rounds.mjs)
    q="$FAKE_DIR/rounds-queue"; code=$(head -1 "$q"); sed -i 1d "$q"
    echo "done rounds 2 code $code"; exit ${code:-0} ;;
esac
"""


def campaign(launch=0, rounds=(0,), chunks=1):
    d = tempfile.mkdtemp()
    node = os.path.join(d, 'node')
    open(node, 'w').write(FAKE)
    os.chmod(node, os.stat(node).st_mode | stat.S_IEXEC)
    open(os.path.join(d, 'rounds-queue'), 'w').write(''.join(f'{c}\n' for c in rounds))
    env = {**os.environ, 'PATH': f'{d}:{os.environ["PATH"]}', 'FAKE_DIR': d, 'FAKE_LAUNCH': str(launch),
           'EVID': os.path.join(d, 'evid'), 'CAMPAIGN_PAUSE': '0'}
    p = subprocess.run(['bash', os.path.join(TOOLS, 'campaign.sh'), 'small', 'small', 'normal', str(chunks), '2', 'test'],
                       capture_output=True, text=True, env=env, timeout=60)
    return p, d


class Campaign(unittest.TestCase):
    def test_complete_chunks_succeed(self):
        p, _ = campaign(rounds=(0, 0), chunks=2)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_a_failed_launch_fails_the_campaign(self):
        p, _ = campaign(launch=1)
        self.assertNotEqual(p.returncode, 0, p.stdout)
        self.assertIn('launch failed', p.stdout)

    def test_an_incomplete_round_run_fails_the_campaign_and_keeps_its_evidence(self):
        p, d = campaign(rounds=(2,))
        self.assertNotEqual(p.returncode, 0, p.stdout)
        self.assertTrue(os.path.exists(os.path.join(d, 'evid', 'raw', 'test-c1', 'rounds.log')))

    def test_code_3_is_retried_in_the_same_session(self):
        p, _ = campaign(rounds=(3, 0))
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        p, _ = campaign(rounds=(3, 3, 3))
        self.assertNotEqual(p.returncode, 0, p.stdout)

    def test_a_refused_viewport_or_speed_fails_the_campaign(self):
        for code in (4, 5):
            p, _ = campaign(rounds=(code,))
            self.assertNotEqual(p.returncode, 0, p.stdout)


if __name__ == '__main__':
    unittest.main()
