"""The proof boundary: what the comparison of endpoints found settled, as each endpoint showed it, handed to the
computing program unchanged.

`EndpointComparison.deadline_passed` alone decides which block is settled, by the settings file's rule, and
returns one report for each endpoint: the boundary block as that endpoint serves it, and the block that
certifies it there (the endpoint's latest block under a count of blocks, the block its tag names under a chain
tag). `mine_epoch.release_rule_arguments` writes those reports as `perp-miner`'s arguments and invents nothing,
so the C program's release rule checks what the endpoints really showed.

The endpoints are the scripted ones of tests/test_perp_endpoint_comparison.py; the C program is built from its
source into a temporary directory (make, a C compiler and GMP).
"""
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'perp_miner'))
sys.path.insert(0, str(ROOT / 'tests'))

import mine_epoch  # noqa: E402
from test_perp_endpoint_comparison import Comparing, block_hash, honest, past_the_deadline  # noqa: E402

DEADLINE = 1_000_007     # block 104, dated 1,000,008, is the first of the true history at or after it
MINER = None


def setUpModule():
    global MINER
    build = tempfile.mkdtemp(prefix='perp-miner-boundary-')
    unittest.addModuleCleanup(shutil.rmtree, build, ignore_errors=True)
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={build}'], check=True)
    MINER = pathlib.Path(build) / 'perp-miner'


def started(*endpoints, **how):
    comparing = Comparing(*endpoints, **how)
    return comparing.start(), comparing


def release_rule(arguments, clock=DEADLINE + 100):
    done = subprocess.run([str(MINER), 'release-rule', '--commit-deadline', str(DEADLINE), '--clock', str(clock),
                           *arguments], capture_output=True, text=True)
    return json.loads(done.stdout)


class BlockCountTests(unittest.TestCase):
    def setUp(self):
        # Both endpoints serve the true history to block 105; the second has one more block, 106.
        self.compared, _ = started(past_the_deadline(honest()), past_the_deadline(honest()).add_block(1_000_012),
                                   settled_blocks=2)
        self.boundary = self.compared.deadline_passed(DEADLINE)

    def test_each_endpoint_reports_the_boundary_block_and_its_own_latest_block(self):
        self.assertTrue(self.boundary.passed)
        self.assertEqual([(report.number, report.hash, report.timestamp, report.certified.number)
                          for report in self.boundary.reports],
                         [(104, block_hash(104), 1_000_008, 105), (104, block_hash(104), 1_000_008, 106)])
        self.assertEqual([report.certified.hash for report in self.boundary.reports],
                         [block_hash(105), block_hash(106)])

    def test_the_computing_program_is_given_the_reports_as_they_are(self):
        self.assertEqual(mine_epoch.release_rule_arguments(self.compared.settings, self.boundary), [
            '--settled-blocks', '2',
            '--boundary-report', f'104:{block_hash(104)}:1000008:105',
            '--boundary-report', f'104:{block_hash(104)}:1000008:106'])

    def test_the_c_release_rule_releases_on_the_real_reports(self):
        answer = release_rule(mine_epoch.release_rule_arguments(self.compared.settings, self.boundary))
        self.assertEqual((answer['release'], answer['code']), (True, None))

    def test_the_c_release_rule_checks_each_endpoints_real_latest_block(self):
        # Under three blocks the first endpoint's latest block, 105, settles only 103: the C rule sees that in
        # the report itself. A report written as "boundary + blocks - 1" could not show it.
        arguments = mine_epoch.release_rule_arguments(self.compared.settings, self.boundary)
        arguments[1] = '3'
        answer = release_rule(arguments)
        self.assertEqual((answer['release'], answer['code']), (False, 'boundary_not_settled'))


class ChainTagTests(unittest.TestCase):
    def test_each_endpoint_reports_the_block_its_tag_names_and_the_c_rule_releases(self):
        first, second = past_the_deadline(honest()), past_the_deadline(honest())
        first.tags['safe'], second.tags['safe'] = 104, 105
        compared, _ = started(first, second, settled_tag='safe')
        boundary = compared.deadline_passed(DEADLINE)
        self.assertEqual([(report.number, report.certified.number) for report in boundary.reports],
                         [(104, 104), (104, 105)])
        arguments = mine_epoch.release_rule_arguments(compared.settings, boundary)
        self.assertEqual(arguments, ['--settled-tag', 'safe',
                                     '--tag-boundary-report', f'104:{block_hash(104)}:1000008:104',
                                     '--tag-boundary-report', f'104:{block_hash(104)}:1000008:105'])
        answer = release_rule(arguments)
        self.assertEqual((answer['release'], answer['settled_rule']), (True, {'rule': 'chain_tag', 'tag': 'safe'}))


class NothingSettledTests(unittest.TestCase):
    def test_no_settled_block_gives_no_reports_and_the_c_rule_withholds(self):
        first, second = honest(), honest()
        first.tags['safe'], second.tags['safe'] = None, 103
        compared, _ = started(first, second, settled_tag='safe')
        boundary = compared.deadline_passed(DEADLINE)
        self.assertEqual((boundary.passed, boundary.reports), (False, ()))
        answer = release_rule(mine_epoch.release_rule_arguments(compared.settings, boundary))
        self.assertEqual((answer['release'], answer['code']), (False, 'no_boundary_block'))


if __name__ == '__main__':
    unittest.main()
