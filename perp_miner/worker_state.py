"""What the EVM worker (`keep_mining.py`) keeps in its directory, and whether a saved epoch is taken up again.

The directory (`--dir`, mode 0700) holds three files of the worker's: `worker.json`, its state, in the one
versioned format below; `worker.lock`, which one running worker holds for as long as it runs, with its process
id; and `worker.stop`, the request to stop. `WorkerDirectory` is the only reader and writer of the three, so
`status`, `stop` and the worker agree on them.

`restart` is the decision a starting worker makes for each epoch an earlier run left unfinished, from the saved
job and what the chain answers now; it reads nothing itself. `Totals` counts what a worker has said, for
`status`: instance state of one worker, carried over through the state file.

Nothing in the state file is computed from a result: a commitment, the path of the saved values and the
deadlines.
"""
from dataclasses import dataclass
import fcntl
import json
import os
import time

from mine_epoch import WORK_WINDOW, Refused

STATE_FILE, LOCK_FILE, STOP_FILE = 'worker.json', 'worker.lock', 'worker.stop'
STATE_VERSION = 1
STATE_FIELDS = ('chain_id', 'mine', 'recipient', 'epochs', 'taken', 'latest_epoch', 'outstanding', 'totals',
                'finished', 'stopped', 'computing', 'jobs')
JOB_FIELDS = ('epoch', 'phase', 'identity', 'start', 'commit_deadline', 'proof_deadline', 'commitment',
              'values_file', 'committed', 'over', 'dead')
COUNTED = ('committed', 'proved', 'collected', 'unpaid_work', 'not_committed', 'abandoned', 'skipped')


def job_record(**values):
    """One saved epoch of the state file: exactly the fields of JOB_FIELDS."""
    if set(values) != set(JOB_FIELDS):
        raise ValueError(f'a saved epoch has exactly the fields {", ".join(JOB_FIELDS)}')
    return {name: values[name] for name in JOB_FIELDS}


def new_state(**values):
    """A state of this version: exactly the fields of STATE_FIELDS, its jobs made by `job_record`."""
    if set(values) != set(STATE_FIELDS):
        raise ValueError(f'a worker state has exactly the fields {", ".join(STATE_FIELDS)}')
    return dict(version=STATE_VERSION, pid=os.getpid(), **{name: values[name] for name in STATE_FIELDS})


class Totals:
    """The steps of COUNTED a worker has said in its directory, and the reward it collected."""

    def __init__(self, saved=None):
        self._totals = dict(saved or {})

    def count(self, step, fields):
        if step in COUNTED:
            self._totals[step] = self._totals.get(step, 0) + 1
        if step == 'collected' and fields.get('reward') is not None:
            self._totals['reward_collected'] = str(int(self._totals.get('reward_collected', '0'))
                                                   + int(fields['reward']))

    def as_dict(self):
        return dict(self._totals)


class WorkerDirectory:
    def __init__(self, path):
        self.path = str(path)
        self._lock = None
        self._written = None        # the state last written, without its time

    def _file(self, name):
        return os.path.join(self.path, name)

    # ------------------------------------------------------------------ the lock

    def lease(self, attempts=40):
        """Hold the lock for as long as this process lives: one worker for one directory. Refused
        (`already_running`, with the holder's process id) when another worker holds it. A stop asked of an
        earlier run is cleared. The descriptor is not inherited, so a computing program never holds the lock."""
        descriptor = os.open(self._file(LOCK_FILE), os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
        for attempt in range(attempts):
            try:
                fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if attempt + 1 < attempts:
                    time.sleep(.05)
        else:
            os.close(descriptor)
            raise Refused('already_running', f'another worker is running with the directory {self.path}',
                          field='dir', pid=self.holder())
        os.ftruncate(descriptor, 0)
        os.write(descriptor, str(os.getpid()).encode())
        self._lock = descriptor
        try:
            os.unlink(self._file(STOP_FILE))
        except FileNotFoundError:
            pass

    def holder(self):
        """The process id of the worker that holds the lock, or None when no worker runs here."""
        try:
            descriptor = os.open(self._file(LOCK_FILE), os.O_RDONLY | os.O_NOFOLLOW)
        except OSError:
            return None
        try:
            fcntl.flock(descriptor, fcntl.LOCK_SH | fcntl.LOCK_NB)
            fcntl.flock(descriptor, fcntl.LOCK_UN)
            return None
        except BlockingIOError:
            text = os.read(descriptor, 32).decode(errors='replace').strip()
            return int(text) if text.isdigit() else 0
        finally:
            os.close(descriptor)

    # ------------------------------------------------------------------ the request to stop

    def request_stop(self):
        if os.path.isdir(self.path):
            os.close(os.open(self._file(STOP_FILE), os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW, 0o600))

    def stop_requested(self):
        return os.path.exists(self._file(STOP_FILE))

    # ------------------------------------------------------------------ the state

    def read(self):
        """The last saved state; empty when no worker has saved one. A state this version did not write
        (another version, or a job without every field) is refused, not guessed at."""
        try:
            with open(self._file(STATE_FILE)) as file:
                state = json.load(file)
        except FileNotFoundError:
            return {}
        except (OSError, ValueError) as error:
            raise Refused('invalid_field', f'the worker state in {self.path} cannot be read: {error}', field='dir')
        jobs = state.get('jobs', []) if type(state) is dict else None
        if (type(state) is not dict or state.get('version') != STATE_VERSION or type(jobs) is not list
                or any(type(job) is not dict or not set(JOB_FIELDS) <= set(job) for job in jobs)):
            raise Refused('invalid_field', f'the worker state in {self.path} is not a version {STATE_VERSION} '
                          'worker state: move it aside to start afresh', field='dir')
        return state

    def write(self, state):
        """Write `state` (made by `new_state`) atomically, with the time, and only when it changed since the last
        write. Whether it was written."""
        text = json.dumps(state, sort_keys=True)
        if text == self._written:
            return False
        path = self._file(STATE_FILE)
        descriptor = os.open(path + '.new', os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, 0o600)
        with os.fdopen(descriptor, 'w') as file:
            json.dump(dict(state, updated_at=round(time.time(), 3)), file, sort_keys=True)
            file.flush()
            os.fsync(file.fileno())
        os.replace(path + '.new', path)
        self._written = text
        return True


# ---------------------------------------------------------------------- the restart decision

@dataclass(frozen=True)
class ChainAnswers:
    """What the chain shows now of a saved epoch."""
    identity: dict          # the epoch's starting block, its hash and the seed
    claimed: bool           # the recipient holds a verified or collected claim of the epoch
    recorded: bool | None   # the mine holds the saved commitment; None for a job saved without one


@dataclass(frozen=True)
class Restart:
    action: str             # 'resume' (kept as a job), 'recompute' (computed again by the loop) or 'discard'
    code: str | None        # why a discarded epoch is not resumed; None when there is nothing to say
    committed: bool         # a resumed job's commitment is on the chain
    untaken: bool           # the epoch no longer counts among those this run has taken


def restart(saved, answers, latest):
    """What a starting worker does with a saved epoch that is neither over nor lost. The chain decides: a
    changed seed and a claim already held end it; a commitment the mine holds is proved once its deadline has
    passed; one it does not hold is sent while its work window is open; a computation is started again while its
    epoch is the latest one in its work window. Anything else can no longer be finished and is discarded."""
    if answers.identity != saved['identity']:
        return Restart('discard', 'seed_changed', False, False)
    if answers.claimed:
        return Restart('discard', None, False, False)
    if saved['commitment'] is None:
        if saved['epoch'] != latest['number'] or latest['state'] != WORK_WINDOW:
            return Restart('discard', 'work_window_closed', False, True)
        return Restart('recompute', None, False, True)
    if answers.recorded:
        return Restart('resume', None, True, False)
    if latest['block_timestamp'] >= saved['commit_deadline'] or saved['epoch'] != latest['number']:
        return Restart('discard', 'work_window_closed', False, False)
    return Restart('resume', None, False, False)
