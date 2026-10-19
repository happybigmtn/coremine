#!/usr/bin/env python3
"""The reference miner left running: every epoch it computes, commits, proves the epoch before and collects.

This is the EVM mining worker: the one command that starts, resumes, reports on and stops mining on an EVM chain.

    python -B perp_miner/keep_mining.py [start] --settings <chain settings file> --mine 0x<mine> \\
        --recipient 0x<address> --sending-key-file <file> --dir <directory for saved values> \\
        [--epochs <n>] [--highest-gas-price <wei>] [--non-local-chain-id <chain number>]
    python -B perp_miner/keep_mining.py status --dir <directory>
    python -B perp_miner/keep_mining.py stop --dir <directory> [--wait-seconds <s>]

Before it signs anything it checks that the mine and its token have code and that the sending key can pay for
one epoch's transactions at the highest gas price it would bid (`refused` with `no_code` or
`insufficient_funds`). Its jobs are saved in `worker.json` in the directory, which one running worker holds
locked, so that a worker that is stopped or killed and started again with the same directory proves and
collects every epoch it had committed. `status` and `stop` print one JSON line each.

It is `mine_epoch.py` kept going: the same reads through the comparison of the user's endpoints, the same
computing program `perp-miner` (which alone holds a result until its release rule lets it go), the same
separate sending key and no key of the recipient. What is new is decided here:

- the proof of one epoch is asked for and built while the next epoch is being computed;
- a proof goes out in `mine` with the collections that are due, and with the commitment of the latest epoch
  when the two can share a call. Whether they can is a matter of timing: with `c` the seconds after the start
  of the latest epoch at which its commitment is predicted to be ready, `m` the proof margin, `P` the proof
  window and `d` the seconds by which the latest epoch started late, the proof is held for the commitment
  only while `c + m <= P - d`. Otherwise the proof is sent as soon as it is built and the commitment
  follows by itself: two transactions an epoch, which is what a machine of the reference speed sends;
- a proof is never held past the proof margin, whatever was predicted;
- a pending transaction is replaced at a higher gas price on a schedule that reaches the user's highest
  price before the deadline, and a proof that still is not included is reported as unpaid work;
- the benchmark's verdict is provisional, so the first delay computation made from beginning to end is
  measured: the program says what share of the work window was left when it finished and whether that is
  below a stated percentage (`--least-margin-percent`), and says so again for any later epoch that is.

A proof that misses its window earns nothing. Nothing here promises one transaction an epoch.

The local chain or a chain with a checked configuration by default, as `mine_epoch.py`: a settings file of any
other chain is refused before the key file is read, unless `--non-local-chain-id` gives that settings file's
chain number again: the explicit opt-in.
Research code that nobody has reviewed; running it authorizes no deployment and no use of capital, and the
opt-in authorizes neither.
"""
import argparse
import fcntl
import json
import os
import queue
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from mine_epoch import (EPOCH_STARTED, FIX_SEED, PROOF, REFUSALS, SEED_PENDING, START_EPOCH, WORK_WINDOW,
                        PRIVATE_UMASK, ZERO_ADDRESS, ZERO_WORD, Refused, Run, as_hex, options, private_directory,
                        selector)
from mine_epoch import say as print_step
from eth_abi import decode, encode
from eth_utils import keccak
from perp_services.chain_view import ChainViewError, RpcError
from perp_services.endpoint_comparison import Refusal

MINE = f'mine((uint256,bytes32),{PROOF},(uint256,address)[])'
NO_COMMITMENT = (0, bytes(32))
NO_PROOF = (0, ZERO_ADDRESS, b'', b'', 0, 0, ZERO_ADDRESS, False, bytes(32), 0, [], b'')
PROOF_SKIPPED = keccak(text='ProofSkipped(uint256,address,uint256,bytes4)')
COLLECTION_SKIPPED = keccak(text='CollectionSkipped(uint256,address,uint256,bytes4)')
COLLECTED = keccak(text='Collected(uint256,address,uint256,uint256,address,address)')
SKIPS = REFUSALS | {keccak(text=signature)[:4]: code for signature, code in {
    'EpochNotFinal(uint256,uint8)': 'epoch_not_final',
    'NoVerifiedClaim(uint256,address)': 'no_verified_claim',
    'AlreadyCollected(uint256,address)': 'already_collected',
    'ItemGasBelowMinimum()': 'item_gas_below_minimum',
}.items()}

# What the parts of one `mine` call use on the built mine, rounded up from the record of ticket 202
# (docs/tickets/perp/202-mine-one-transaction-an-epoch.md): a start of an epoch 119,461, the first collection
# 118,503 and each further one 66,192, a commitment 32,050. They were measured on a local node and not on any
# public chain, where the measurement of the deployment gates replaces them. A proof is counted at the least
# gas of an item, which the mine reports and which is set above the dearest proof.
TRANSACTION_GAS = 21_000
CALL_DATA_GAS = 16                 # for each byte of call data, at most
ADVANCE_GAS = 130_000
FIRST_COLLECTION_GAS = 120_000
NEXT_COLLECTION_GAS = 70_000
COMMITMENT_GAS = 40_000
ADVANCE_LIMIT = 2 * ADVANCE_GAS + 200_000   # the limit `submit` gives a call it estimates: twice, and a margin
GAS_HEADROOM_PERCENT = 5
ATTEMPTS = 3                       # how often a part that the chain skipped or refused is sent again

# The worker's files in its directory (`--dir`, mode 0700): what it is doing, the lock one running worker holds
# for as long as it runs, and the request to stop.
STATE_FILE, LOCK_FILE, STOP_FILE = 'worker.json', 'worker.lock', 'worker.stop'
STATE_VERSION = 1
COUNTED = ('committed', 'proved', 'collected', 'unpaid_work', 'not_committed', 'abandoned', 'skipped')
TOTALS = {}                        # the steps of COUNTED said so far in this directory, and the reward collected


def say(step, **fields):
    """Print one step, and count it in the totals that `status` reports."""
    if step in COUNTED:
        TOTALS[step] = TOTALS.get(step, 0) + 1
    if step == 'collected' and fields.get('reward') is not None:
        TOTALS['reward_collected'] = str(int(TOTALS.get('reward_collected', '0')) + int(fields['reward']))
    print_step(step, **fields)


JOB_FIELDS = frozenset({'epoch', 'phase', 'identity', 'start', 'commit_deadline', 'proof_deadline', 'commitment',
                        'values_file', 'committed', 'over', 'dead'})


def read_state(directory):
    """The worker's last saved state in `directory`; empty when no worker has saved one. A state this version did
    not write (another version, or a job without every field `save` writes) is refused, not guessed at."""
    try:
        with open(os.path.join(directory, STATE_FILE)) as file:
            state = json.load(file)
    except FileNotFoundError:
        return {}
    except (OSError, ValueError) as error:
        raise Refused('invalid_field', f'the worker state in {directory} cannot be read: {error}', field='dir')
    jobs = state.get('jobs', []) if type(state) is dict else None
    if (type(state) is not dict or state.get('version') != STATE_VERSION or type(jobs) is not list
            or any(type(job) is not dict or not JOB_FIELDS <= set(job) for job in jobs)):
        raise Refused('invalid_field', f'the worker state in {directory} is not a version {STATE_VERSION} worker '
                      'state: move it aside to start afresh', field='dir')
    return state


def lock_holder(directory):
    """The process id of the worker that holds the lock of `directory`, or None when no worker runs there."""
    try:
        descriptor = os.open(os.path.join(directory, LOCK_FILE), os.O_RDONLY | os.O_NOFOLLOW)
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


def command_line(pid):
    """The arguments of process `pid`, or None when there is no such process (or no /proc to ask)."""
    try:
        with open(f'/proc/{pid}/cmdline', 'rb') as file:
            return [part.decode(errors='replace') for part in file.read().split(b'\0') if part]
    except OSError:
        return None


def computing_in(pid, directory):
    """Whether process `pid` is a computing program's `run` that saves its values in `directory`."""
    arguments = command_line(pid) or []
    return 'run' in arguments and any(arguments[index:index + 2] == ['--dir', str(directory)]
                                      for index in range(len(arguments)))


def status(directory):
    """`keep_mining.py status --dir <directory>`: one JSON line about the worker of that directory."""
    state, holder = read_state(directory), lock_holder(directory)
    say('status', dir=str(directory), running=holder is not None, pid=holder,
        stop_requested=os.path.exists(os.path.join(directory, STOP_FILE)),
        stopped=state.get('stopped', False), finished=state.get('finished', False),
        chain_id=state.get('chain_id'), mine=state.get('mine'), recipient=state.get('recipient'),
        latest_epoch=state.get('latest_epoch'), epochs=state.get('epochs'), taken=state.get('taken', 0),
        jobs=[{name: job[name] for name in ('epoch', 'phase', 'commit_deadline', 'proof_deadline')}
              for job in state.get('jobs', [])],
        outstanding=state.get('outstanding', []), totals=state.get('totals', {}),
        updated_at=state.get('updated_at'))
    return 0


def stop(directory, wait_seconds):
    """`keep_mining.py stop --dir <directory>`: ask the worker of that directory to stop, and wait for it.

    The request is a file in the directory, which the worker looks for at every look, and SIGTERM to the
    worker that holds the directory's lock. The worker stops its computation, saves its state and ends; a
    later start goes on from that state."""
    if os.path.isdir(directory):
        os.close(os.open(os.path.join(directory, STOP_FILE), os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW, 0o600))
    holder = lock_holder(directory)
    if holder and 'keep_mining' in ' '.join(command_line(holder) or []):
        os.kill(holder, signal.SIGTERM)
    end = time.time() + wait_seconds
    while lock_holder(directory) is not None and time.time() < end:
        time.sleep(.1)
    stopped = lock_holder(directory) is None
    say('stop', dir=str(directory), requested=True, was_running=holder is not None, pid=holder, stopped=stopped)
    return 0 if stopped else 1


def replacement_schedule(first, highest, sent_at, reach_at, least_increase_percent, steps):
    """When a pending transaction is replaced and at what gas price: a list of (clock, price).

    The prices rise by one constant factor from the first bid to the user's highest price, which is the last
    of them and is due at `reach_at`; the replacements are evenly spaced from `sent_at`. There are `steps`
    of them, or as many fewer as it takes for every one to be at least `least_increase_percent` above the
    price before it, which is what a node asks of a replacement. None when the highest price is not that far
    above the first bid, or when the first bid is nothing (an endpoint that reports a gas price of zero), from
    which no factor rises.
    """
    if first <= 0:
        return []
    for count in range(steps, 0, -1):
        prices = [first] + [highest if step == count else int(first * (highest / first) ** (step / count))
                            for step in range(1, count + 1)]
        if all(later * 100 >= earlier * (100 + least_increase_percent)
               for earlier, later in zip(prices, prices[1:])):
            return [(sent_at + (reach_at - sent_at) * step / count, prices[step]) for step in range(1, count + 1)]
    return []


def mine_gas_limit(call_data_bytes, collections, proof, commitment, least, reserve):
    """The gas limit of a `mine` call, set here because a node's estimate comes out too low: the call does not
    fail when an item is skipped for want of gas.

    An item is started only if the least gas of an item can be handed to it after the reserve for every item
    still to report is kept back, and a call hands on 63 of every 64 units. The limit is the most that any
    item needs to be started, counting what the items before it use, with a few percent of headroom.
    """
    uses = ([FIRST_COLLECTION_GAS] + [NEXT_COLLECTION_GAS] * (collections - 1) if collections else [])
    uses += [least] * bool(proof) + [COMMITMENT_GAS] * bool(commitment)
    spent = TRANSACTION_GAS + CALL_DATA_GAS * call_data_bytes + ADVANCE_GAS
    needed = spent + sum(uses)
    for index, use in enumerate(uses):
        needed = max(needed, spent + (least + reserve * (len(uses) - index)) * 64 // 63 + 1_000)
        spent += use
    return needed * (100 + GAS_HEADROOM_PERCENT) // 100


class Background:
    """One call made beside the main loop, so that building a proof does not stop the loop."""

    def __init__(self, function, *arguments):
        self.value = self.error = None
        self.thread = threading.Thread(target=self._call, args=(function, arguments), daemon=True)
        self.thread.start()

    def _call(self, function, arguments):
        try:
            self.value = function(*arguments)
        except BaseException as error:      # handed to the main loop, which ends the run with it
            self.error = error

    def done(self):
        return not self.thread.is_alive()

    def take(self):
        if self.error is not None:
            raise self.error
        return self.value


class Job:
    """One epoch this miner works on, from its seed to its verified claim or to the reason there is none."""

    def __init__(self, number, identity, latest):
        self.number, self.identity = number, identity
        self.start, self.commit_deadline = latest['start'], latest['commit_deadline']
        self.proof_deadline = latest['proof_deadline']
        self.process = self.launched_at = self.h = self.spacing = None
        self.lines = queue.Queue()
        self.result = self.ready_at = None     # the computing program's `result`, and the clock when it came
        self.commit_tx = self.proof_tx = None  # the pending transaction that carries the part
        self.committed = self.dead = False     # dead: there is, or will be, no commitment to prove against
        self.proving = self.proof = self.asked_at = self.answers = None
        self.over = False                      # the claim is verified, or the proof is given up
        self.commit_tries = self.proof_tries = 0
        self.predicted = None                  # the clock at which the next commitment was last predicted


class Pending:
    """One transaction of the sending key that the chain has not included yet, with every bid made for it."""

    def __init__(self, action, data, gas, nonce, parts):
        self.action, self.data, self.gas, self.nonce, self.parts = action, data, gas, nonce, parts
        self.bids = []          # (gas price, transaction hash), lowest first
        self.schedule = []      # (clock, gas price) of the replacements still to make
        self.highest = None
        self.unread = False     # whether the last look could not read its receipt (the endpoint did not answer)


class Mining(Run):
    def __init__(self, args, **runtime):
        super().__init__(args, **runtime)
        self.margin = self.settings.miner.proof_margin_seconds
        self.block_gas = min(kind.gas_limit for kind in self.settings.block_kinds)
        self.increase = self.settings.stuck_transaction_replacement['least_gas_price_increase_percent']
        self.jobs = {}                 # epoch number -> Job
        self.taken = 0                 # epochs this run has started to compute
        self.pending = []              # Pending, in the order they were sent
        self.outstanding = set()       # epochs with a verified claim of the recipient not yet collected
        self.starting, self.seeding = set(), set()   # epochs for which a start or a seed fix is pending
        self.seconds_per_squaring = args.seconds_per_squaring
        self.margin_said = False       # whether the margin of the first full epoch has been reported
        self.told = set()
        self.stopping = False          # set by SIGTERM
        self.latest_number = None
        self.state_text = None         # the state last saved, without its time
        TOTALS.clear()

    # ------------------------------------------------------------------ the run

    def run(self):
        private_directory(self.args.dir)
        self.lease()
        state = read_state(self.args.dir)
        self.adopt(state)
        self.mine_code_bytes = self.deployed('mine', self.mine)
        self.begin()
        (self.least, _), (self.reserve,), (limit,) = self.read([
            ('itemGas()', [], [], ['uint256', 'uint256']), ('itemReserveGas()', [], [], ['uint256']),
            ('maxCollections()', [], [], ['uint256'])])[0]
        self.collections = min(limit, self.args.collections_per_call or limit)
        self.preflight()
        say('plan', proof_margin_seconds=self.margin, collections_per_call=self.collections,
            block_gas_limit=self.block_gas, epochs=self.args.epochs,
            highest_gas_price=self.args.highest_gas_price and str(self.args.highest_gas_price),
            seconds_per_squaring=self.seconds_per_squaring,
            least_margin_percent=self.args.least_margin_percent)
        ended, resumed = None, False
        try:
            latest = self.latest()
            self.latest_number = latest['number']
            self.resume(state, latest)
            resumed = True
            self.look_back(latest['number'])
            while True:
                self.transactions()
                self.seeds(latest)
                self.work(latest)
                self.proofs(latest)
                self.decide(latest)
                self.tend(latest)
                if self.finished():
                    ended = 'finished'
                    break
                if self.stop_requested():
                    ended = 'stopped'
                    break
                self.save()
                self.pause()
                latest = self.latest()
                self.latest_number = latest['number']
        finally:
            for job in self.jobs.values():
                self.stop(job)
            if resumed:     # until every saved epoch is taken up, the earlier run's state is the only record of them
                self.save(finished=ended == 'finished', stopped=ended == 'stopped')
        if ended == 'stopped':
            say('stopped', epoch=self.latest_number, taken=self.taken,
                jobs=[dict(epoch=job.number, phase=self.phase(job)) for _, job in sorted(self.jobs.items())],
                detail='a later start with the same directory goes on from here')
        else:
            say('done')

    # ------------------------------------------------------------------ the directory: lock, state and stop

    def lease(self):
        """Hold the lock of the directory for as long as this process lives: one worker for one directory.
        The computing program is started without the lock's descriptor, so a stray one never holds it."""
        descriptor = os.open(os.path.join(self.args.dir, LOCK_FILE), os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
        for _ in range(40):
            try:
                fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                time.sleep(.05)
        else:
            os.close(descriptor)
            raise Refused('already_running', f'another worker is running with the directory {self.args.dir}',
                          field='dir', pid=lock_holder(self.args.dir))
        os.ftruncate(descriptor, 0)
        os.write(descriptor, str(os.getpid()).encode())
        self.lock = descriptor
        try:
            os.unlink(os.path.join(self.args.dir, STOP_FILE))      # a stop asked of an earlier run
        except FileNotFoundError:
            pass

    def adopt(self, state):
        """Take up the state an earlier run left in the directory: refused when it is of another mine,
        recipient or chain. A computing program that earlier run left behind is stopped."""
        if not state:
            return
        mine = dict(chain_id=self.settings.chain_id, mine=self.mine, recipient=self.recipient)
        theirs = {name: state.get(name) for name in mine}
        if (theirs['chain_id'] != mine['chain_id'] or int(theirs['mine'] or '0', 16) != int(self.mine, 16)
                or int(theirs['recipient'] or '0', 16) != int(self.recipient, 16)):
            raise Refused('invalid_field', 'the directory holds the work of another chain, mine or recipient: give '
                          'each its own directory', field='dir', **{f'directory_{name}': value
                                                                   for name, value in theirs.items()})
        TOTALS.update(state.get('totals', {}))
        for pid in state.get('computing', []):
            if computing_in(pid, self.args.dir):
                os.kill(pid, signal.SIGKILL)
                for _ in range(100):
                    if command_line(pid) is None:
                        break
                    time.sleep(.05)
                say('stale_computation_ended', pid=pid)

    def stop_requested(self):
        return self.stopping or os.path.exists(os.path.join(self.args.dir, STOP_FILE))

    def phase(self, job):
        if job.dead:
            return 'lost'
        if job.over:
            return 'over'
        if job.proof is not None or job.proof_tx is not None:
            return 'proving'
        if job.committed:
            return 'committed'
        return 'computed' if job.result is not None else 'computing'

    def save(self, finished=False, stopped=False):
        """Write what this worker is doing to the state file, atomically and only when it changed. Nothing in
        it is computed from a result: a commitment, the path of the saved values and the deadlines."""
        state = dict(
            version=STATE_VERSION, pid=os.getpid(), chain_id=self.settings.chain_id, mine=self.mine,
            recipient=self.recipient, epochs=self.args.epochs, taken=self.taken, latest_epoch=self.latest_number,
            outstanding=sorted(self.outstanding), totals=dict(TOTALS), finished=finished, stopped=stopped,
            computing=[job.process.pid for job in self.jobs.values()
                       if job.process is not None and job.process.poll() is None],
            jobs=[dict(epoch=job.number, phase=self.phase(job), identity=job.identity, start=job.start,
                       commit_deadline=job.commit_deadline, proof_deadline=job.proof_deadline,
                       commitment=job.result and job.result['commitment'], values_file=self.values_file(job),
                       committed=job.committed, over=job.over, dead=job.dead)
                  for _, job in sorted(self.jobs.items())])
        text = json.dumps(state, sort_keys=True)
        if text == self.state_text:
            return
        path = os.path.join(self.args.dir, STATE_FILE)
        descriptor = os.open(path + '.new', os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, 0o600)
        with os.fdopen(descriptor, 'w') as file:
            json.dump(dict(state, updated_at=round(time.time(), 3)), file, sort_keys=True)
            file.flush()
            os.fsync(file.fileno())
        os.replace(path + '.new', path)
        self.state_text = text

    def resume(self, state, latest):
        """Take up the epochs an earlier run of this directory left unfinished. The chain decides: a claim that
        is verified is collected as any outstanding one, a commitment the mine holds is proved once its deadline
        has passed, one it does not hold is sent while the work window is open, and a computation that was
        running is started again (the computing program goes on from its saved values) while its epoch is the
        latest one in its work window. What can no longer be finished is said and its saved values deleted."""
        if not state or state.get('finished'):
            return
        self.taken = state.get('taken', 0)
        for saved in state.get('jobs', []):
            if saved['over'] or saved['dead']:
                continue
            number = saved['epoch']
            job = Job(number, saved['identity'], saved)
            lost = dict(epoch=number, commit_deadline=saved['commit_deadline'],
                        proof_deadline=saved['proof_deadline'])
            if self.identity(number) != saved['identity']:
                self.discard(saved, 'seed_changed', lost)
                continue
            (claimed, _, _), = self.read([('claim(uint256,address)', ['uint256', 'address'],
                                           [number, self.recipient], ['uint8', 'uint256', 'address'])])[0]
            if claimed:
                self.discard(saved, None, lost)
                continue
            if saved['commitment'] is None:
                self.taken -= 1
                if number != latest['number'] or latest['state'] != WORK_WINDOW:
                    self.discard(saved, 'work_window_closed', lost)
                else:
                    say('resumed', phase='computing', **lost)
                continue
            job.result = dict(commitment=saved['commitment'], saved_values_file=saved['values_file'])
            (recorded,), = self.read([('commitmentRecorded(uint256,bytes32)', ['uint256', 'bytes32'],
                                       [number, bytes.fromhex(saved['commitment'][2:])], ['bool'])])[0]
            if recorded:
                job.committed = True
            elif latest['block_timestamp'] >= saved['commit_deadline'] or number != latest['number']:
                self.discard(saved, 'work_window_closed', lost)
                continue
            self.jobs[number] = job
            say('resumed', phase=self.phase(job), commitment=saved['commitment'], **lost)

    def discard(self, saved, code, lost):
        """Delete the saved values of an epoch an earlier run left that nothing more is done for."""
        try:
            os.unlink(saved['values_file'])
        except OSError:
            pass
        if code is not None:
            say('not_resumed', code=code, **lost)

    # ------------------------------------------------------------------ before anything is signed

    def deployed(self, field, address):
        """The size of the code at `address` as every endpoint reports it; refused when any reports none."""
        sizes = set()
        for rpc in self.rpcs:
            try:
                sizes.add(len(rpc('eth_getCode', [address, 'latest'])) // 2 - 1)
            except (RpcError, OSError) as error:
                raise Refused('unavailable', f'an endpoint did not say what code is at the {field}: {error}',
                              field=field)
        if 0 in sizes:
            raise Refused('no_code', f'there is no contract at {address}: check the {field} address and the chain '
                          'of the settings file', field=field, address=address)
        return max(sizes)

    def epoch_gas(self):
        """The most gas one epoch's transactions are given: a start and a seed fix, each by `advance()`, and a
        `mine` call that carries a proof, a commitment and as many collections as one call takes."""
        data = selector(MINE) + encode(
            ['(uint256,bytes32)', PROOF, '(uint256,address)[]'],
            [(1, bytes(32)), (1, ZERO_ADDRESS, bytes(256), bytes(256), 0, 0, ZERO_ADDRESS, False, bytes(32), 0, [],
                              b''), [(1, ZERO_ADDRESS)] * self.collections])
        return (2 * ADVANCE_LIMIT
                + mine_gas_limit(len(data), self.collections, True, True, self.least, self.reserve))

    def preflight(self):
        """Refuse, before anything is signed, a token without code and a sending key that cannot pay for one
        epoch at the highest gas price this run would bid."""
        token_bytes = self.deployed('token', self.token)
        try:
            seen = int(self.rpcs[0]('eth_gasPrice', []), 16)
            balance = int(self.rpcs[0]('eth_getBalance', [self.account.address, 'latest']), 16)
        except (RpcError, OSError) as error:
            raise Refused('unavailable', f'the endpoint did not give the gas price and the balance: {error}')
        highest = self.args.highest_gas_price or self.args.highest_gas_price_multiple * seen
        gas = self.epoch_gas()
        checked = dict(sender=self.account.address, balance=str(balance), gas=str(gas),
                       highest_gas_price=str(highest), needed=str(gas * highest))
        if balance < gas * highest:
            raise Refused('insufficient_funds', 'the sending key cannot pay for the transactions of one epoch at '
                          'the highest gas price: fund it, or lower --highest-gas-price', field='sending-key-file',
                          **checked)
        say('preflight', mine_code_bytes=self.mine_code_bytes, token_code_bytes=token_bytes, gas_price_seen=str(seen),
            **checked)

    def finished(self):
        return (self.args.epochs is not None and self.taken >= self.args.epochs and not self.outstanding
                and all(job.over or job.dead for job in self.jobs.values()))

    def once(self, *key):
        """Whether this is the first time `key` comes up: what is said once is said through this."""
        first = key not in self.told
        self.told.add(key)
        return first

    def look_back(self, number):
        """Claims the recipient holds from before this run, verified and not collected."""
        epochs = range(max(1, number - self.args.look_back + 1), number + 1)
        if epochs:
            states = self.read([('claim(uint256,address)', ['uint256', 'address'], [epoch, self.recipient],
                                 ['uint8', 'uint256', 'address']) for epoch in epochs])[0]
            self.outstanding = {epoch for epoch, (state, _, _) in zip(epochs, states) if state == 1}
        say('outstanding', epochs=sorted(self.outstanding), looked_back=len(epochs))

    def read_from(self, block_number, calls):
        """Answers from a block at or after `block_number`: what a transaction included there left behind."""
        while True:
            values, answer = self.read(calls)
            if answer.block_number >= block_number:
                return values
            self.pause()

    # ------------------------------------------------------------------ computing

    def duration(self):
        """The seconds one whole computation takes at the speed this machine was measured at; None before."""
        return self.seconds_per_squaring and self.seconds_per_squaring * self.fixed['squarings']

    def work(self, latest):
        for job in list(self.jobs.values()):
            self.drain(job)
        number = latest['number']
        if (latest['state'] != WORK_WINDOW or number in self.jobs
                or self.args.epochs is not None and self.taken >= self.args.epochs):
            return
        identity = self.identity(number)
        if identity['seed'] != latest['seed'] or identity['seed'] == ZERO_WORD:
            return      # the epoch was replaced between two reads
        for other in self.jobs.values():       # one computation at a time, on one core
            if other.process is not None and other.result is None and not other.dead:
                self.stop(other)
                other.dead = True
                self.forget(other)
                say('abandoned', epoch=other.number, code='work_window_closed',
                    detail='the computation was not finished when the next epoch started')
        # What is settled about epochs long past is let go, so that a run without an end does not grow.
        for old in [old for old, job in self.jobs.items() if (job.over or job.dead) and old < number - 2]:
            del self.jobs[old]
        self.told = {key for key in self.told if key[1] >= number - 2}
        say('seed', epoch=number, **identity, commit_deadline=latest['commit_deadline'],
            proof_deadline=latest['proof_deadline'])
        job = self.jobs[number] = Job(number, identity, latest)
        left, needed = latest['commit_deadline'] - self.clock(), self.duration()
        if needed is not None and needed > left:
            # Start again only if enough of the work window remains.
            job.dead = True
            say('skipped', epoch=number, code='not_enough_work_window', seconds_left=round(left, 3),
                seconds_needed=round(needed, 3))
            return
        self.taken += 1
        private_directory(self.args.dir)
        job.launched_at = self.clock()
        job.process = subprocess.Popen([str(self.args.computer), 'run', *self.statement(number, identity['seed'])],
                                       stdout=subprocess.PIPE, text=True, umask=PRIVATE_UMASK)
        threading.Thread(target=self.listen, args=(job.process, job.lines), daemon=True).start()

    @staticmethod
    def listen(process, lines):
        for line in process.stdout:
            lines.put(line)
        lines.put(None)

    def drain(self, job):
        """Print what the computing program printed since the last look, and take its `result`."""
        while True:
            try:
                line = job.lines.get_nowait()
            except queue.Empty:
                return
            if job.dead:
                continue                        # stopped here: what it still printed is of no use
            if line is None:
                if job.process.wait() or job.result is None:
                    raise SystemExit(job.process.returncode or 1)   # its `refused` or `failed` line is printed
                return
            step = json.loads(line)
            if step['step'] == 'start':
                job.spacing = step['spacing']
            elif step['step'] == 'base':
                job.h = step['h']
            elif step['step'] == 'result':
                job.result, job.ready_at = step, self.clock()
                # The speed is the computing time the program reports, and only from a run that made at least
                # half of the squarings. A run resumed near the end of its computation is mostly starting, the
                # base and the check of the saved values: measured on it, the speed would seem many times slower
                # than it is, every later epoch would be skipped for want of time and none would measure it again.
                if 2 * step['squarings_this_run'] >= self.fixed['squarings'] and step['compute_seconds'] > 0:
                    self.seconds_per_squaring = step['compute_seconds'] / step['squarings_this_run']
            if step['step'] != 'done':
                say(**step)
            if step['step'] == 'result' and step['squarings_this_run'] == self.fixed['squarings']:
                self.speed_margin(job)

    def speed_margin(self, job):
        """What a computation made from beginning to end left of the work window, in percent of it: said for
        the first such epoch whatever it is, and afterwards for every epoch below the stated percentage. The
        time is this machine's clock from starting the computing program to its result, with whatever else
        the core was doing meanwhile, the proof of the epoch before included."""
        window, needed = job.commit_deadline - job.start, job.ready_at - job.launched_at
        margin = 100 * (1 - needed / window)
        below = margin < self.args.least_margin_percent
        if below or not self.margin_said:
            say('speed_margin', epoch=job.number, seconds_needed=round(needed, 3), work_window=window,
                margin_percent=round(margin, 3), least_margin_percent=self.args.least_margin_percent,
                below=below, first_full_epoch=not self.margin_said)
        self.margin_said = True

    def values_file(self, job):
        if job.result is not None:
            return job.result['saved_values_file']
        if job.h is not None and job.spacing is not None:
            return str(Path(self.args.dir) / f'{job.h[2:]}-spacing-{job.spacing}.values')
        return ''

    def stop(self, job):
        if job.process is not None and job.process.poll() is None:
            job.process.kill()
            job.process.wait()

    def forget(self, job):
        """The saved values of an epoch that is proved or lost are of no further use. Called wherever a job
        becomes over or dead with its computation stopped: nothing else deletes them, and a run without an end
        would otherwise keep one file for every epoch it lost."""
        try:
            os.unlink(self.values_file(job))
        except OSError:
            pass

    # ------------------------------------------------------------------ the seed, checked again

    def seeds(self, latest):
        """The latest epoch is read at every look: a job whose epoch is gone or has another seed is checked."""
        for job in list(self.jobs.values()):
            if job.over or job.dead or job.number < latest['number']:
                continue
            if job.number > latest['number'] or job.identity['seed'] != latest['seed']:
                self.changed(job)

    def changed(self, job):
        """Check the starting block and the seed of `job` against the chain. If either changed, the saved
        values of the old seed are discarded, the job is dropped and the epoch is looked at afresh."""
        if self.identity(job.number) == job.identity:
            return False
        self.stop(job)
        self.seed_changed(job.number, job.identity, dict(saved_values_file=self.values_file(job)))
        if self.jobs.get(job.number) is job:
            del self.jobs[job.number]
            self.taken -= not job.dead
        job.dead = True
        return True

    # ------------------------------------------------------------------ the proof of an earlier epoch

    def proofs(self, latest):
        """Ask for the proof of every committed epoch whose commitment deadline has passed, beside the
        computation of the latest epoch. The release rule of the computing program decides."""
        chain = latest['block_timestamp']
        for number in sorted(self.jobs):
            job = self.jobs[number]
            if not job.committed or job.over or job.proof is not None or chain < job.commit_deadline:
                continue
            if job.proving is not None:
                if not job.proving.done():
                    continue
                steps, job.proving = job.proving.take(), None
                if 'release' in steps and 'proof' in steps:
                    held, job.proof = steps['release'], steps
                    say('released', epoch=number, commit_deadline=job.commit_deadline, clock=held['clock'],
                        boundary_block=held['boundary_block'], boundary_hash=held['boundary_hash'],
                        boundary_timestamp=held['boundary_timestamp'], endpoints=held['endpoints'],
                        answers=job.answers)
                    continue
                refusal = steps.get('refused') or dict(code='unavailable', try_again='next_block', detail='')
                self.withheld(job, refusal['code'], refusal.get('try_again'), refusal['detail'],
                              try_again_at=refusal.get('try_again_at'))
            if chain >= job.proof_deadline or self.clock() >= job.proof_deadline:
                self.unpaid(job, 'outside_proof_window', 'the proof window closed before the release rule '
                            'allowed a proof; none was sent')
                continue
            if job.asked_at == latest['block_number']:
                continue                        # asked again at the next block
            job.asked_at = latest['block_number']
            try:
                boundary = self.comparison.deadline_passed(job.commit_deadline)
            except Refusal as refusal:
                self.withheld(job, refusal.code, 'when_endpoints_change' if refusal.code == 'endpoint_not_trusted'
                              else 'next_block', str(refusal))
                continue
            except (ChainViewError, OSError) as error:
                self.withheld(job, 'unavailable', 'next_block', f'no answer from one block: {type(error).__name__}')
                continue
            if not boundary.passed:
                self.withheld(job, 'deadline_not_reached', 'next_block', 'no settled block is dated at or after '
                              'the commitment deadline', try_again_at=job.commit_deadline)
                continue
            job.answers = boundary.label
            job.proving = Background(self.ask_for_proof, number, job.identity['seed'], job.commit_deadline,
                                     boundary)

    def withheld(self, job, code, try_again, detail, **fields):
        if self.once('withheld', job.number, code):
            say('waiting', epoch=job.number, code=code, try_again=try_again, detail=detail, sent='nothing_sent',
                released=False, **fields)

    def unpaid(self, job, code, detail, **fields):
        """The work of `job` earns nothing: its proof was not verified inside its proof window."""
        job.over = True
        self.forget(job)
        say('unpaid_work', epoch=job.number, what='proof', code=code, detail=detail,
            proof_deadline=job.proof_deadline, **fields)

    # ------------------------------------------------------------------ what is sent, and when

    def decide(self, latest):
        chain, number = latest['block_timestamp'], latest['number']
        now = max(chain, int(self.clock()))
        for job in self.jobs.values():
            self.expire(job, chain)
        proving = next((self.jobs[n] for n in sorted(self.jobs) if self.in_hand(self.jobs[n])), None)
        committing = self.jobs.get(number)
        if (committing is None or committing.result is None or committing.committed or committing.dead
                or committing.commit_tx is not None or latest['state'] != WORK_WINDOW):
            committing = None
        if proving is not None:
            reason = self.send_proof_now(proving, committing, latest, now)
            if reason is None or self.changed(proving):
                return
            if committing is not None and self.changed(committing):
                committing = None
            self.send_mine(proving, committing, self.due(), reason, latest)
        elif committing is not None:
            awaited = any(job.committed and not job.over and job.proof_tx is None for job in self.jobs.values())
            if awaited and committing.commit_deadline - now > self.margin:
                return      # a proof is being built: the commitment waits for it, though not past the margin
            if not self.changed(committing):
                self.send_commitment(committing)
        elif all(job.over or job.dead for job in self.jobs.values()) and not any(
                pending.parts.get('collections') for pending in self.pending):
            # No proof is coming that could carry them.
            due = self.due()
            if due:
                self.send_mine(None, None, due, 'collections_only', latest)

    def in_hand(self, job):
        return job.proof is not None and not job.over and job.proof_tx is None

    def expire(self, job, chain):
        """Say what a passed deadline cost. Nothing is sent for a part whose window has closed."""
        if not job.committed and not job.dead and chain >= job.commit_deadline and not self.unread(job.commit_tx):
            self.stop(job)
            job.dead = True
            self.forget(job)
            if job.result is None:
                say('abandoned', epoch=job.number, code='work_window_closed',
                    detail='the computation was not finished at the commitment deadline')
            else:
                say('not_committed', epoch=job.number, commit_deadline=job.commit_deadline,
                    **self.why_not(job.commit_tx, 'work_window_closed'))
        if ((job.proof is not None or job.proof_tx is not None) and not job.over and chain >= job.proof_deadline
                and not self.unread(job.proof_tx)):
            reason = self.why_not(job.proof_tx, 'outside_proof_window')
            self.unpaid(job, reason.pop('code'), 'the proof was not included before the proof deadline', **reason)

    def unread(self, pending):
        """Whether the transaction that carries a part is pending and its receipt could not be read at this
        look. The chain may have included it before the deadline, so the part is not given up, and the saved
        values are kept, until a look reads the receipt or reads that there is none."""
        return pending is not None and pending in self.pending and pending.unread

    def why_not(self, pending, otherwise):
        """Why a part was not included in time: the reason, and the bids when a transaction carried it."""
        if pending is None or pending not in self.pending:
            return dict(code=otherwise)
        try:
            seen = str(int(self.rpcs[0]('eth_gasPrice', []), 16))
        except (RpcError, OSError):
            seen = None
        at_highest = pending.bids[-1][0] >= pending.highest
        return dict(code='gas_price_above_highest' if at_highest else 'not_included',
                    highest_gas_price=str(pending.highest), last_gas_price=str(pending.bids[-1][0]),
                    gas_price_seen=seen, transactions=[transaction for _, transaction in pending.bids])

    def send_proof_now(self, job, committing, latest, now):
        """Why the proof in hand is sent at this look, or None while it is held."""
        margin = self.rule('proof-margin-rule', '--now', str(now), '--proof-deadline', str(job.proof_deadline),
                           '--margin', str(self.margin))
        if margin['send_now']:
            return 'margin_reached'             # never held past the margin, whatever was predicted
        if committing is not None:
            return 'commitment_ready'
        if latest['number'] <= job.number:
            # No later epoch has started. The miner starts it with this proof after its own derived wait.
            if latest['due'] == START_EPOCH and self.wait_over('start', latest['number'] + 1):
                return 'start_due'
            return self.hold(job, 'own_wait')
        job.predicted = self.next_ready(latest)
        if job.predicted is not None and job.predicted + self.margin <= job.proof_deadline:
            return self.hold(job, 'shared_call')
        return 'no_shared_call'

    def hold(self, job, what):
        if self.once('holding', job.number, what):
            say('holding', epoch=job.number, held_for=what, not_past=job.proof_deadline - self.margin)

    def next_ready(self, latest):
        """The clock at which the commitment of the latest epoch is predicted to be ready; None when no
        commitment is coming or this machine's speed has not been measured."""
        duration, job = self.duration(), self.jobs.get(latest['number'])
        if duration is None:
            return None
        if job is None:
            may_take = self.args.epochs is None or self.taken < self.args.epochs
            return self.clock() + duration if may_take and latest['state'] in (SEED_PENDING, WORK_WINDOW) else None
        if job.dead or job.committed or job.commit_tx is not None or job.launched_at is None:
            return None
        return job.launched_at + duration if job.ready_at is None else job.ready_at

    def due(self):
        """The collections that go with the next call: final epochs with a verified claim not yet collected,
        oldest first, and no more than one call carries."""
        carried = {epoch for pending in self.pending for epoch in pending.parts.get('collections', ())}
        epochs = sorted(self.outstanding - carried)
        if not epochs:
            return []
        rewards = self.read([('rewardOf(uint256)', ['uint256'], [epoch], ['bool', 'uint256']) for epoch in epochs])[0]
        return [epoch for epoch, (final, _) in zip(epochs, rewards) if final][:self.collections]

    def send_mine(self, proving, committing, collections, reason, latest):
        def call():
            proof, commitment = NO_PROOF, NO_COMMITMENT
            if proving is not None:
                released = proving.proof
                proof = (proving.number, self.recipient, bytes.fromhex(released['release']['y'][2:]),
                         bytes.fromhex(released['proof']['pi'][2:]), released['prime']['hint'], 0, ZERO_ADDRESS,
                         False, bytes(32), 0, [], b'')
            if committing is not None:
                commitment = (committing.number, bytes.fromhex(committing.result['commitment'][2:]))
            data = selector(MINE) + encode(
                ['(uint256,bytes32)', PROOF, '(uint256,address)[]'],
                [commitment, proof, [(epoch, self.recipient) for epoch in collections]])
            return data, mine_gas_limit(len(data), len(collections), proving is not None, committing is not None,
                                        self.least, self.reserve)

        data, gas = call()
        if gas > self.block_gas and proving is not None and (committing is not None or collections):
            # The composition would not fit a block. The commitment is left out first, and goes by itself; if
            # the rest still does not fit, the proof is sent alone.
            wanted = dict(commitment_epoch=committing and committing.number, collections=collections)
            committing = None
            data, gas = call()
            if gas > self.block_gas:
                collections = []
                data, gas = call()
            say('does_not_fit', block_gas_limit=self.block_gas, proof_epoch=proving.number, **wanted,
                sent='proof_with_collections' if collections else 'proof_alone', gas=gas)
        if proving is not None:
            self.timing(proving, committing, latest, reason)
        now = self.clock()
        reach = [now + self.margin]
        if proving is not None:
            reach = [proving.proof_deadline - self.margin]
            if reach[0] <= now:                 # the margin is reached: half of what is left
                reach = [now + (proving.proof_deadline - now) / 2]
        if committing is not None:
            reach.append(now + (committing.commit_deadline - now) / 2)
        parts = dict(proof=proving, commitment=committing, collections=collections)
        if latest['due'] == START_EPOCH:        # the call starts the epoch, whatever becomes of its parts
            parts['start'] = latest['number'] + 1
        elif latest['state'] == SEED_PENDING:   # and fixes a seed that is waiting
            parts['seed'] = latest['number']
        pending = self.submit('mine', data, gas, parts, min(reach), reason=reason)
        if pending is None:
            return
        self.starting.add(parts.get('start'))
        self.seeding.add(parts.get('seed'))
        if proving is not None:
            proving.proof_tx, proving.proof_tries = pending, proving.proof_tries + 1
        if committing is not None:
            committing.commit_tx, committing.commit_tries = pending, committing.commit_tries + 1

    def timing(self, job, committing, latest, reason):
        """Say the quantities of the condition for a shared call as they stood when the proof was sent."""
        later = latest['number'] > job.number
        ready = committing.ready_at if committing is not None else job.predicted
        c = round(ready - latest['start'], 3) if later and ready is not None else None
        P = job.proof_deadline - job.commit_deadline
        d = latest['start'] - job.commit_deadline if later else None
        say('timing', epoch=latest['number'] if later else None, proof_epoch=job.number, c=c, m=self.margin,
            P=P, d=d, shares_a_call=c is not None and c + self.margin <= P - d,
            sent='with_commitment' if committing is not None else 'proof_first', reason=reason,
            seconds_per_squaring=self.seconds_per_squaring)

    def send_commitment(self, job):
        data = selector('recordCommitment(uint256,bytes32)') + encode(
            ['uint256', 'bytes32'], [job.number, bytes.fromhex(job.result['commitment'][2:])])
        now = self.clock()
        pending = self.submit('record_commitment', data, None, dict(commitment=job),
                              now + (job.commit_deadline - now) / 2)
        if pending is None:
            job.commit_tries += 1
            if job.commit_tries >= ATTEMPTS:
                job.dead = True
                self.forget(job)
                say('not_committed', epoch=job.number, commit_deadline=job.commit_deadline,
                    code='refused_in_simulation')
            return
        job.commit_tx, job.commit_tries = pending, job.commit_tries + 1

    # ------------------------------------------------------------------ starting an epoch and fixing its seed

    def tend(self, latest):
        """At most one `advance()`, by the rules of decentralized-operation.md, section 4.1. A start that a
        ready proof can carry is left to `mine`, which `decide` sends."""
        number = latest['number']
        if latest['due'] == START_EPOCH:
            if (number + 1 not in self.starting and self.wait_over('start', number + 1)
                    and not any(self.in_hand(job) for job in self.jobs.values())):
                self.advance('start', number + 1, self.starting)
        elif latest['state'] == SEED_PENDING and number not in self.seeding:
            if self.started == number and self.seed_sent != number:
                self.seed_sent = number     # this address started the epoch: again, for the next block
                self.advance('seed', number, self.seeding)
            elif self.wait_over('seed', number) and latest['due'] == FIX_SEED:
                self.advance('seed', number, self.seeding)

    def advance(self, what, epoch, sending):
        if self.submit('advance', selector('advance()'), None, {what: epoch}, self.clock() + self.margin):
            sending.add(epoch)

    # ------------------------------------------------------------------ transactions of the sending key

    def submit(self, action, data, gas, parts, reach_at, **said):
        """Sign and hand over one transaction and remember it as pending. A single call that the mine would
        refuse is not sent. Returns the pending transaction, or None when nothing was sent."""
        sender, rpc = self.account.address, self.rpcs[0]
        try:
            if gas is None:
                estimate = int(rpc('eth_estimateGas', [{'from': sender, 'to': self.mine, 'data': as_hex(data)},
                                                       'pending']), 16)
                gas = 2 * estimate + 200_000
            seen = int(rpc('eth_gasPrice', []), 16)
            nonce = int(rpc('eth_getTransactionCount', [sender, 'pending']), 16)
        except RpcError as error:
            reason = error.args[0].get('data') if error.args and type(error.args[0]) is dict else None
            reason = reason if type(reason) is str else '0x'
            code = REFUSALS.get(bytes.fromhex(reason[2:10]) if len(reason) >= 10 else b'', 'refused_in_simulation')
            say('not_sent', action=action, code=code, reason=reason[:10], sent='nothing_sent',
                **self.described(parts))
            return None
        except OSError as error:
            say('not_sent', action=action, code='unavailable', reason=type(error).__name__, sent='nothing_sent',
                **self.described(parts))
            return None
        # The lowest nonce the node does not count and no pending transaction holds: a nonce that a dropped
        # transaction gave back is taken again though a later transaction is still pending, so no gap stays.
        held = {other.nonce for other in self.pending}
        while nonce in held:
            nonce += 1
        pending = Pending(action, data, gas, nonce, parts)
        pending.highest = self.args.highest_gas_price or self.args.highest_gas_price_multiple * seen
        first, now = min(pending.highest, seen), self.clock()
        # Made before the hand-over: once an endpoint holds the transaction, nothing may stop it being tracked.
        pending.schedule = replacement_schedule(first, pending.highest, now, reach_at, self.increase,
                                                self.args.replacement_steps)
        if not self.bid(pending, first):
            return None
        self.pending.append(pending)
        say('submitted', action=action, nonce=pending.nonce, gas=gas, gas_price=str(first),
            highest_gas_price=str(pending.highest), reach_highest_at=round(reach_at, 3),
            replacements_planned=len(pending.schedule), transaction=pending.bids[0][1],
            **self.described(parts), **said)
        return pending

    @staticmethod
    def described(parts):
        described = {name: parts[name] for name in ('start', 'seed') if name in parts}
        for name in ('proof', 'commitment'):
            if parts.get(name) is not None:
                described[f'{name}_epoch'] = parts[name].number
        if parts.get('collections'):
            described['collections'] = parts['collections']
        return described

    def bid(self, pending, price):
        """Sign `pending` at `price` and hand it to the first endpoint that takes it."""
        signed = self.account.sign_transaction(dict(
            to=bytes.fromhex(self.mine[2:]), data=as_hex(pending.data), value=0, chainId=self.settings.chain_id,
            nonce=pending.nonce, gas=pending.gas, gasPrice=price))
        raw, problems, no_answer = as_hex(signed.raw_transaction), [], False
        for endpoint in self.rpcs:
            try:
                pending.bids.append((price, endpoint('eth_sendRawTransaction', [raw])))
                return True
            except RpcError as error:       # the endpoint answered, and refused it
                problems.append(str(error))
            except OSError as error:        # no answer: the endpoint may hold it
                no_answer = True
                problems.append(str(error))
        if no_answer:
            # Not "nothing sent": the transaction is held as pending by the hash computed here, and looked for
            # on the chain like any other.
            pending.bids.append((price, as_hex(signed.hash)))
            say('sent', action=pending.action, transaction=pending.bids[-1][1], block_number=None,
                code='sent_unconfirmed', sent='sent_unknown', nonce=pending.nonce, gas_price=str(price),
                reason=f'no answer to the hand-over: {problems}'[:300], **self.described(pending.parts))
            return True
        say('not_sent', action=pending.action, code='unavailable', sent='nothing_sent', nonce=pending.nonce,
            gas_price=str(price), reason=f'no endpoint took the transaction: {problems}',
            **self.described(pending.parts))
        return False

    def transactions(self):
        """Look for every pending transaction on the chain; replace one whose next bid is due."""
        rpc = self.rpcs[0]
        for pending in list(self.pending):
            receipt, pending.unread = None, False
            try:
                for price, transaction in reversed(pending.bids):
                    receipt = rpc('eth_getTransactionReceipt', [transaction])
                    if receipt is not None:
                        break
            except (RpcError, OSError):
                pending.unread = True       # not "no receipt": `expire` gives nothing up on this look
                continue
            if receipt is not None:
                self.pending.remove(pending)
                self.landed(pending, receipt, price, transaction)
            elif pending.schedule and self.clock() >= pending.schedule[0][0]:
                _, price = pending.schedule.pop(0)
                replaced = pending.bids[-1][1]
                if self.bid(pending, price):
                    say('replaced', action=pending.action, nonce=pending.nonce, gas_price=str(price),
                        highest_gas_price=str(pending.highest), transaction=pending.bids[-1][1],
                        replaces=replaced, replacements_left=len(pending.schedule))
            elif not pending.schedule and self.gone(pending):
                self.dropped(pending)

    def gone(self, pending):
        """Whether no endpoint holds `pending` any more, on the chain or waiting. Asked only once its
        replacements are used up: until then the next bid puts the transaction back. An endpoint holds it when
        it counts a waiting transaction of the sender at this nonce, or shows one of the bids by its hash. An
        endpoint that does not answer leaves it unknown, which is not gone."""
        sender = self.account.address
        try:
            for endpoint in self.rpcs:
                included = int(endpoint('eth_getTransactionCount', [sender, 'latest']), 16)
                waiting = int(endpoint('eth_getTransactionCount', [sender, 'pending']), 16)
                if included <= pending.nonce < waiting:
                    return False
                if any(endpoint('eth_getTransactionByHash', [transaction]) is not None
                       for _, transaction in pending.bids):
                    return False
        except (RpcError, OSError, ValueError, TypeError):
            return False
        return True

    def dropped(self, pending):
        """Let go of a transaction that no endpoint shows: it will get no receipt. Its nonce is free again, so
        that later transactions do not wait behind a gap, and what it carried is sent again while its window
        is open."""
        self.pending.remove(pending)
        parts = pending.parts
        self.starting.discard(parts.get('start'))
        self.seeding.discard(parts.get('seed'))
        if parts.get('proof') is not None and parts['proof'].proof_tx is pending:
            parts['proof'].proof_tx = None
        if parts.get('commitment') is not None and parts['commitment'].commit_tx is pending:
            parts['commitment'].commit_tx = None
        say('dropped', action=pending.action, nonce=pending.nonce, code='not_included', sent='sent_known',
            transactions=[transaction for _, transaction in pending.bids],
            detail='no endpoint shows the transaction on the chain or waiting; its nonce is free again',
            **self.described(pending.parts))

    def landed(self, pending, receipt, price, transaction):
        block = int(receipt['blockNumber'], 16)
        say('sent', action=pending.action, transaction=transaction, block_number=block,
            code='executed' if receipt['status'] == '0x1' else 'refused_on_chain', sent='sent_known',
            gas_price=str(price), replacements=len(pending.bids) - 1, **self.described(pending.parts))
        logs = [([bytes.fromhex(topic[2:]) for topic in log['topics']], bytes.fromhex(log['data'][2:]))
                for log in receipt['logs'] if int(log['address'], 16) == int(self.mine, 16)]
        for topics, _ in logs:
            if topics[0] == EPOCH_STARTED:
                self.started = int.from_bytes(topics[1], 'big')
        parts = pending.parts
        self.starting.discard(parts.get('start'))
        self.seeding.discard(parts.get('seed'))
        if parts.get('collections'):
            self.after_collections(parts['collections'], logs, block)
        if parts.get('proof') is not None:
            self.after_proof(parts['proof'], logs, block)
        if parts.get('commitment') is not None:
            self.after_commitment(parts['commitment'], block)

    @staticmethod
    def skipped(logs, event, epoch):
        """The reason the mine gave for skipping the item of `epoch`, as a code; None when it skipped none."""
        for topics, data in logs:
            if topics[0] == event and int.from_bytes(topics[1], 'big') == epoch:
                reason = decode(['uint256', 'bytes4'], data)[1]
                return SKIPS.get(reason, 'skipped_without_reason' if reason == bytes(4) else as_hex(reason))
        return None

    def after_commitment(self, job, block):
        if self.jobs.get(job.number) is not job or job.committed or job.dead:
            return
        job.commit_tx = None
        commitment = job.result['commitment']
        recorded, = self.read_from(block, [('commitmentRecorded(uint256,bytes32)', ['uint256', 'bytes32'],
                                            [job.number, bytes.fromhex(commitment[2:])], ['bool'])])[0]
        if recorded:
            job.committed = True
            say('committed', epoch=job.number, commitment=commitment, tip='0', payee=ZERO_ADDRESS)
        elif job.commit_tries >= ATTEMPTS:
            job.dead = True
            self.forget(job)
            say('not_committed', epoch=job.number, commit_deadline=job.commit_deadline, code='commitment_missing')

    def after_proof(self, job, logs, block):
        if job.over:
            return
        job.proof_tx = None
        state, tip, paid_to = self.read_from(block, [('claim(uint256,address)', ['uint256', 'address'],
                                                      [job.number, self.recipient],
                                                      ['uint8', 'uint256', 'address'])])[0]
        if state:
            job.over = True
            self.forget(job)
            self.outstanding.add(job.number)
            say('proved', epoch=job.number, recipient=self.recipient, tip=str(tip), paid_to=paid_to)
        elif job.proof_tries >= ATTEMPTS:
            self.unpaid(job, self.skipped(logs, PROOF_SKIPPED, job.number) or 'proof_invalid',
                        'the mine holds no verified claim for the recipient')

    def after_collections(self, epochs, logs, block):
        states = self.read_from(block, [('claim(uint256,address)', ['uint256', 'address'], [epoch, self.recipient],
                                         ['uint8', 'uint256', 'address']) for epoch in epochs]
                                + [('balanceOf(address)', ['address'], [self.recipient], ['uint256'], self.token)])
        (balance,) = states.pop()
        for epoch, (state, _, _) in zip(epochs, states):
            if state != 2:
                say('collection_skipped', epoch=epoch, recipient=self.recipient,
                    code=self.skipped(logs, COLLECTION_SKIPPED, epoch) or 'not_collected')
                continue
            self.outstanding.discard(epoch)
            paid = [decode(['uint256', 'uint256', 'address'], data) for topics, data in logs
                    if topics[0] == COLLECTED and int.from_bytes(topics[1], 'big') == epoch]
            to_recipient, tip_paid = paid[0][:2] if paid else (None, None)
            say('collected', epoch=epoch, recipient=self.recipient,
                reward=None if to_recipient is None else str(to_recipient + tip_paid),
                tip_paid=None if tip_paid is None else str(tip_paid), recipient_balance=str(balance))


def main(argv=None):
    parser = options(__doc__.splitlines()[0])
    parser.add_argument('--epochs', type=int, help='take this many epochs, prove and collect them, and end; '
                        'without it the program runs until it is stopped')
    parser.add_argument('--highest-gas-price', type=int, help='the highest gas price ever bid, in the smallest '
                        'unit of the gas token; without it, a multiple of the price seen when a transaction is '
                        'first sent')
    parser.add_argument('--highest-gas-price-multiple', type=int, default=8,
                        help='that multiple (default 8)')
    parser.add_argument('--replacement-steps', type=int, default=6,
                        help='the most replacements of one pending transaction (default 6)')
    parser.add_argument('--collections-per-call', type=int,
                        help='the most collections one call carries; never more than the mine takes')
    parser.add_argument('--look-back', type=int, default=24,
                        help='how many epochs back uncollected claims are looked for at the start (default 24)')
    parser.add_argument('--seconds-per-squaring', type=float,
                        help='this machine\'s measured speed, used until the program has measured an epoch itself')
    parser.add_argument('--least-margin-percent', type=float, default=10,
                        help='report an epoch whose computation leaves less than this share of the work window, '
                        'in percent (default 10; a machine of the reference speed leaves 20)')
    parser.add_argument('--non-local-chain-id', type=int,
                        help='send transactions on a chain that is not a local one: the chain number of the '
                        'settings file, given again as the explicit opt-in. Without it only a local chain on this '
                        'machine is mined on')
    argv = sys.argv[1:] if argv is None else list(argv)
    if argv and argv[0] in ('status', 'stop'):
        control = argparse.ArgumentParser(description=f'{argv[0]} the worker of a directory')
        control.add_argument('--dir', required=True, help='the directory the worker was started with')
        control.add_argument('--wait-seconds', type=float, default=60,
                             help='stop: how long to wait for the worker to end (default 60)')
        given = control.parse_args(argv[1:])
        try:
            return status(given.dir) if argv[0] == 'status' else stop(given.dir, given.wait_seconds)
        except Refused as refusal:
            say('refused', **refusal.fields)
            return 2
    args = parser.parse_args(argv[1:] if argv and argv[0] == 'start' else argv)
    try:
        mining = Mining(args)
        signal.signal(signal.SIGTERM, lambda *_: setattr(mining, 'stopping', True))
        mining.run()
    except Refused as refusal:
        say('refused', **refusal.fields)
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())
