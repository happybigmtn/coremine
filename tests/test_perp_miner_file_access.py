"""Who can read what the reference miner writes, and what it will not write through (ticket 252).

The file of saved values is as secret as the result until the commitment deadline: its last value is the result or
fewer than one spacing of squarings from it. The seam is the program's command line and the directory it is given:
each test starts `perp-miner` under a file-creation mask of its own and then asks the file system for the modes,
or puts a symbolic link where the file would go and looks at what the link points to afterwards.

The expected modes are the two the ticket states, 0700 and 0600, written here as literals. The name of the file is
taken from the published test vectors (`<h>-spacing-<S>.values`, with `h` the vector's own), not from the program.

The modulus is the test modulus, whose factors are public. A passing run authorizes no deployment, signing or use
of capital.
"""
import json
import os
import pathlib
import shutil
import stat
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
VECTORS = json.loads((ROOT / 'docs/specs/perp-mining-vectors/vectors.json').read_text())
MODULUS = VECTORS['modulus']['N']
CASE = {case['name']: case for case in VECTORS['accepted']}['sequential-direct']
SHORT = ['--spacing', '8', '--digit-bits', '8']
VALUES = CASE['base']['h'][2:] + '-spacing-8.values'       # the file of saved values of CASE at that spacing

BUILD = None
MINER = None


def setUpModule():
    """Builds the program from its source into a temporary directory: needs make, a C compiler and GMP."""
    global BUILD, MINER
    BUILD = tempfile.mkdtemp(prefix='perp-miner-build-')
    unittest.addModuleCleanup(shutil.rmtree, BUILD, ignore_errors=True)
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={BUILD}'], check=True)
    MINER = pathlib.Path(BUILD) / 'perp-miner'


def statement():
    mine = CASE['mine']
    return ['--chain-id', str(mine['chain_id']), '--mine', mine['contract'], '--modulus', MODULUS,
            '--squarings', str(mine['T']), '--rounds', str(mine['R']),
            '--epoch', str(CASE['epoch']), '--seed', CASE['seed'], '--recipient', CASE['recipient']]


def mode(path):
    return stat.S_IMODE(os.lstat(path).st_mode)


class FileAccessCase(unittest.TestCase):
    def setUp(self):
        self.hold = pathlib.Path(tempfile.mkdtemp(prefix='perp-miner-access-'))
        self.addCleanup(shutil.rmtree, self.hold, ignore_errors=True)
        self.dir = self.hold / 'values'         # not there yet: the program makes it

    def run_miner(self, mask, directory=None, command='run', arguments=None):
        """Start the program under the file-creation mask `mask`; its exit status and its steps."""
        words = statement() + SHORT if arguments is None else arguments
        done = subprocess.run([str(MINER), command, '--dir', str(directory or self.dir), *words],
                              capture_output=True, text=True, umask=mask)
        return done.returncode, [json.loads(line) for line in done.stdout.splitlines()]


class ModeTests(FileAccessCase):
    def test_under_a_mask_that_takes_nothing_away_the_directory_is_0700_and_the_file_0600(self):
        status, lines = self.run_miner(0o000)
        self.assertEqual(status, 0, lines)
        self.assertEqual(mode(self.dir), 0o700)
        self.assertEqual([path.name for path in self.dir.iterdir()], [VALUES])
        self.assertEqual(mode(self.dir / VALUES), 0o600)

    def test_a_mask_that_takes_the_owners_own_access_away_changes_neither_mode(self):
        # 0377 leaves a new directory 0400 and a new file 0400 when nothing sets the mode afterwards.
        status, lines = self.run_miner(0o377)
        self.assertEqual(status, 0, lines)
        self.assertEqual(mode(self.dir), 0o700)
        self.assertEqual(mode(self.dir / VALUES), 0o600)

    def test_a_file_an_earlier_version_left_readable_by_others_is_0600_after_the_next_run(self):
        self.run_miner(0o000)
        os.chmod(self.dir / VALUES, 0o644)
        status, lines = self.run_miner(0o022)
        self.assertEqual(status, 0, lines)
        self.assertTrue([line for line in lines if line['step'] == 'resume'][0]['resumed'])
        self.assertEqual(mode(self.dir / VALUES), 0o600)

    def test_a_directory_that_was_there_already_keeps_its_mode(self):
        self.dir.mkdir()
        os.chmod(self.dir, 0o750)
        status, lines = self.run_miner(0o000)
        self.assertEqual(status, 0, lines)
        self.assertEqual(mode(self.dir), 0o750)
        self.assertEqual(mode(self.dir / VALUES), 0o600)

    def test_the_directory_the_benchmark_makes_is_0700(self):
        status, lines = self.run_miner(0o000, command='benchmark', arguments=[
            '--modulus', MODULUS, '--squarings', '2048', '--spacing', '64', '--digit-bits', '8'])
        self.assertEqual(status, 0, lines)
        self.assertEqual(mode(self.dir), 0o700)
        self.assertEqual(list(self.dir.iterdir()), [])      # it deletes its saved values at the end


class SymbolicLinkTests(FileAccessCase):
    """A link where the file of saved values would be written: the program stops and what it points to is as it was."""

    def setUp(self):
        super().setUp()
        self.dir.mkdir(mode=0o700)
        self.target = self.hold / 'someone-elses-file'
        os.symlink(self.target, self.dir / VALUES)

    def assert_stopped(self, status, lines):
        self.assertEqual(status, 1, lines)
        self.assertEqual(lines[-1]['step'], 'failed')
        self.assertEqual(lines[-1]['what'], 'open the file of saved values')
        self.assertIn('symbolic link', lines[-1]['detail'])
        self.assertNotIn('result', [line['step'] for line in lines])
        self.assertTrue(os.path.islink(self.dir / VALUES))

    def test_a_link_to_a_file_stops_the_run_and_the_file_keeps_its_bytes_and_its_mode(self):
        # 300 bytes: more than one saved value, so a run that followed the link would trim it to 256 or to none.
        kept = bytes(range(256)) + b'not a saved value, and 300 bytes in all.....'
        self.assertEqual(len(kept), 300)
        self.target.write_bytes(kept)
        os.chmod(self.target, 0o644)
        self.assert_stopped(*self.run_miner(0o000))
        self.assertEqual(self.target.read_bytes(), kept)
        self.assertEqual(mode(self.target), 0o644)

    def test_a_link_to_nothing_stops_the_run_and_nothing_is_made_where_it_points(self):
        self.assert_stopped(*self.run_miner(0o000))
        self.assertFalse(os.path.lexists(self.target))
        self.assertEqual(sorted(path.name for path in self.hold.iterdir()), ['values'])

    def test_proving_stops_at_the_link_too(self):
        deadline = ['--commit-deadline', '1000000000', '--settled-blocks', '2',
                    '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505',
                    '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505']
        self.assert_stopped(*self.run_miner(0o000, command='prove', arguments=statement() + SHORT + deadline))
        self.assertFalse(os.path.lexists(self.target))


if __name__ == '__main__':
    unittest.main()
