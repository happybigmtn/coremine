"""The EVM worker's directory and its restart decision (`perp_miner/worker_state.py`).

`keep_mining.py` keeps its loop; what it leaves in its directory is this module's: the lock one running worker
holds, the request to stop, the state file in one versioned format, and the totals `status` reports. Whether a
saved epoch is taken up again is a pure decision on the saved job and what the chain answers now.

Nothing here opens a connection; the lock is tried from a second process as a second worker would.
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'perp_miner'))

import worker_state  # noqa: E402
from mine_epoch import WORK_WINDOW, PROOF_WINDOW, Refused  # noqa: E402
from worker_state import ChainAnswers, Totals, WorkerDirectory, restart  # noqa: E402

IDENTITY = dict(start_block=10, start_block_hash='0x' + '0a' * 32, seed='0x' + '5e' * 32)


def saved_job(**changes):
    job = dict(epoch=3, phase='committed', identity=IDENTITY, start=1000, commit_deadline=1040, proof_deadline=1080,
               commitment='0x' + 'cd' * 32, values_file='/values', committed=True, over=False, dead=False)
    return dict(job, **changes)


def latest(number=3, state=WORK_WINDOW, block_timestamp=1020):
    return dict(number=number, state=state, block_timestamp=block_timestamp)


class RestartDecisionTests(unittest.TestCase):
    """(saved job, chain answers, latest epoch) -> resume, recompute or discard, and why."""

    TABLE = [
        # name, saved changes, answers, latest, (action, code, committed, untaken)
        ('a changed seed discards it', {}, ChainAnswers(dict(IDENTITY, seed='0x01'), False, True), latest(),
         ('discard', 'seed_changed', False, False)),
        ('a claim already held discards it silently', {}, ChainAnswers(IDENTITY, True, True), latest(),
         ('discard', None, False, False)),
        ('a recorded commitment is resumed committed', {}, ChainAnswers(IDENTITY, False, True), latest(5, PROOF_WINDOW),
         ('resume', None, True, False)),
        ('an unrecorded commitment in its open window is resumed to be sent', {},
         ChainAnswers(IDENTITY, False, False), latest(), ('resume', None, False, False)),
        ('an unrecorded commitment past its deadline is discarded', {}, ChainAnswers(IDENTITY, False, False),
         latest(block_timestamp=1040), ('discard', 'work_window_closed', False, False)),
        ('an unrecorded commitment of an epoch no longer the latest is discarded', {},
         ChainAnswers(IDENTITY, False, False), latest(4), ('discard', 'work_window_closed', False, False)),
        ('a computation of the latest epoch in its work window is computed again', {'commitment': None},
         ChainAnswers(IDENTITY, False, None), latest(), ('recompute', None, False, True)),
        ('a computation of an older epoch is discarded', {'commitment': None},
         ChainAnswers(IDENTITY, False, None), latest(4), ('discard', 'work_window_closed', False, True)),
        ('a computation outside the work window is discarded', {'commitment': None},
         ChainAnswers(IDENTITY, False, None), latest(3, PROOF_WINDOW), ('discard', 'work_window_closed', False, True)),
    ]

    def test_the_table(self):
        for name, changes, answers, now, expected in self.TABLE:
            with self.subTest(name):
                decided = restart(saved_job(**changes), answers, now)
                self.assertEqual((decided.action, decided.code, decided.committed, decided.untaken), expected)


class TotalsTests(unittest.TestCase):
    def test_counted_steps_and_the_reward_collected_are_totalled_from_the_saved_totals_on(self):
        totals = Totals(dict(proved=2, reward_collected='10'))
        for step, fields in (('proved', {}), ('collected', dict(reward='5')), ('collected', dict(reward=None)),
                             ('waiting', {}), ('unpaid_work', {})):
            totals.count(step, fields)
        self.assertEqual(totals.as_dict(), dict(proved=3, collected=2, unpaid_work=1, reward_collected='15'))

    def test_two_workers_keep_totals_of_their_own(self):
        first, second = Totals(), Totals()
        first.count('proved', {})
        self.assertEqual((first.as_dict(), second.as_dict()), ({'proved': 1}, {}))


class DirectoryTests(unittest.TestCase):
    def setUp(self):
        self.path = tempfile.mkdtemp(prefix='worker-state-')
        os.chmod(self.path, 0o700)
        self.addCleanup(__import__('shutil').rmtree, self.path, ignore_errors=True)
        self.directory = WorkerDirectory(self.path)

    def state(self, **changes):
        return dict(worker_state.new_state(chain_id=31337, mine='0x' + '11' * 20, recipient='0x' + '22' * 20,
                                           epochs=None, taken=1, latest_epoch=3, outstanding=[], totals={},
                                           finished=False, stopped=False, computing=[],
                                           jobs=[saved_job()]), **changes)

    def test_a_written_state_is_read_back_and_written_once_while_it_does_not_change(self):
        self.assertEqual(self.directory.read(), {})
        self.assertTrue(self.directory.write(self.state()))
        self.assertFalse(self.directory.write(self.state()))
        read = self.directory.read()
        self.assertEqual({name: read[name] for name in read if name not in ('updated_at', 'pid')},
                         {name: value for name, value in self.state().items() if name != 'pid'})
        self.assertEqual(os.stat(os.path.join(self.path, worker_state.STATE_FILE)).st_mode & 0o777, 0o600)

    def test_a_state_of_another_version_or_with_a_job_missing_a_field_is_refused(self):
        for state in (self.state(version=worker_state.STATE_VERSION + 1),
                      self.state(jobs=[{name: value for name, value in saved_job().items() if name != 'identity'}])):
            with self.subTest(state=state.get('version')):
                with open(os.path.join(self.path, worker_state.STATE_FILE), 'w') as file:
                    json.dump(state, file)
                with self.assertRaises(Refused) as refused:
                    self.directory.read()
                self.assertEqual((refused.exception.fields['code'], refused.exception.fields['field']),
                                 ('invalid_field', 'dir'))

    def test_a_job_record_is_the_one_format_the_state_file_reads(self):
        with self.assertRaises(ValueError):
            worker_state.job_record(**{name: None for name in worker_state.JOB_FIELDS if name != 'dead'})
        self.assertEqual(set(worker_state.job_record(**saved_job())), set(worker_state.JOB_FIELDS))

    def test_one_worker_holds_the_lock_and_another_is_refused_with_its_pid(self):
        self.directory.lease()
        self.assertEqual(self.directory.holder(), os.getpid())
        other = subprocess.run([sys.executable, '-c', (
            'import sys; sys.path.insert(0, sys.argv[1]); from worker_state import WorkerDirectory; '
            'from mine_epoch import Refused\n'
            'try:\n    WorkerDirectory(sys.argv[2]).lease(attempts=1)\n'
            'except Refused as refused:\n    print(refused.fields["code"], refused.fields["pid"])'),
            str(ROOT / 'perp_miner'), self.path], capture_output=True, text=True, timeout=60)
        self.assertEqual(other.stdout.split(), ['already_running', str(os.getpid())], other.stderr)

    def test_a_stop_request_is_seen_and_a_new_lease_clears_one_left_by_an_earlier_run(self):
        self.assertFalse(self.directory.stop_requested())
        self.directory.request_stop()
        self.assertTrue(self.directory.stop_requested())
        self.directory.lease()
        self.assertFalse(self.directory.stop_requested())

    def test_nobody_holds_the_lock_of_a_directory_no_worker_runs_in(self):
        self.assertIsNone(self.directory.holder())


if __name__ == '__main__':
    unittest.main()
