#!/usr/bin/env python3
"""The reference miner on a chain: one command that mines one epoch by its own transactions.

    python -B perp_miner/mine_epoch.py --settings <chain settings file> --mine 0x<mine> --recipient 0x<address> \\
        --sending-key-file <file> --dir <directory for saved values>

It joins three things that exist already and decides nothing of its own about them: the computing
program `perp-miner` (which computes, commits, holds the release rule and the wait rule, and is the
only thing that ever holds the result before it is released), the chain's settings file
(`perp_services/chain_settings.py`) and the comparison of the user's endpoints
(`perp_services/endpoint_comparison.py`). No service is involved: every read goes to the endpoints
of the settings file and every transaction is this program's own.

The recipient is an address. This program takes no key of the recipient and has no option for one;
the transactions are paid by the separate sending key in `--sending-key-file`.

LOCAL CHAIN OR A CHECKED CONFIGURATION. The program refuses a settings file that names neither the local chain
on this machine nor a chain with a checked configuration (`perp_services/sending_chains.py`: a chain listed in
`configurations/checked-chains.json`, with only its endpoints the user's), before it reads the key file or opens a connection. `keep_mining.py` alone has
the explicit opt-in for any other chain, `--non-local-chain-id`.
Research code that nobody has reviewed; running it authorizes no deployment and no use of capital.
"""
import argparse
import json
import os
import selectors
import subprocess
import sys
import time
from time import monotonic as observation_monotonic
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from eth_abi import decode, encode
from eth_account import Account
from eth_utils import keccak
from perp_services.chain_settings import InvalidChainSettings, load_chain_settings
from perp_services.chain_view import ChainViewError, RpcError, http_rpc
from perp_services.sending_chains import NotAdmitted, admit
from perp_services.endpoint_comparison import ComparisonError, EndpointComparison, EndpointsDisagree, Refusal

INTERFACE_VERSION = 2      # the mine's interface version this program was built for
COMPUTER = Path(__file__).resolve().parent / 'build' / 'perp-miner'
ZERO_ADDRESS = '0x' + '00' * 20
ZERO_WORD = '0x' + '00' * 32

# The mine's states and the steps of advance, as `latest()` reports them.
NOT_STARTED, SEED_PENDING, WORK_WINDOW, PROOF_WINDOW, FINAL, VOID = range(6)
STATES = ('not_started', 'seed_pending', 'work_window', 'proof_window', 'final', 'void')
NOTHING, FIX_SEED, START_EPOCH = range(3)
DUE = ('nothing', 'fix_seed', 'start_epoch')

LATEST = ['uint256', 'bytes32', 'uint256', 'uint256', 'uint256', 'uint8', 'uint8']
EPOCH = ['uint64', 'uint64', 'uint256', 'uint256', 'bytes32', 'bytes32', 'bytes32', 'bytes32', 'uint256', 'uint256']
PROOF = '(uint256,address,bytes,bytes,uint16,uint256,address,bool,bytes32,uint256,bytes32[],bytes)'
EPOCH_STARTED = keccak(text='EpochStarted(uint256,uint256,uint256,uint256,uint256)')
COLLECTED = keccak(text='Collected(uint256,address,uint256,uint256,address,address)')
NOT_UNDER_A_ROOT = (False, bytes(32), 0, [])     # how a proof names a commitment recorded directly

# The mine's refusals by the code of docs/specs/prrp/interfaces.md, section 4.
REFUSALS = {keccak(text=signature)[:4]: code for signature, code in {
    'WorkWindowClosed(uint256,uint256)': 'work_window_closed',
    'SeedNotAvailable(uint256)': 'seed_not_available',
    'EpochNotStarted(uint256)': 'seed_not_available',
    'EpochVoid(uint256)': 'epoch_void',
    'ClaimAlreadyVerified(uint256,address)': 'already_verified',
    'NotInProofWindow(uint256,uint8)': 'outside_proof_window',
    'TipAboveMaximum(uint256,uint256)': 'tip_above_maximum',
    'TipNotAuthorized()': 'tip_not_authorized',
    'CommitmentMissing(uint256,bytes32)': 'commitment_missing',
    'ResultNot256Bytes(uint256)': 'proof_invalid',
    'ProofValueNot256Bytes(uint256)': 'proof_invalid',
    'ResultOutOfRange()': 'proof_invalid',
    'ProofValueOutOfRange()': 'proof_invalid',
    'BaseZeroOrOne()': 'proof_invalid',
    'CandidateNotPrime(uint256)': 'proof_invalid',
    'ProofEquationNotSatisfied()': 'proof_invalid',
}.items()}

AGAIN = object()   # the seed changed: what was computed is discarded and the epoch is looked at afresh


class Refused(Exception):
    """The run ends: it cannot go on as stated. `sent` is the field of interfaces.md, section 4."""

    def __init__(self, code, detail, sent='nothing_sent', **fields):
        super().__init__(detail)
        self.fields = dict(code=code, detail=detail, sent=sent, **fields)


def authorize_tip(chain_id, mine, epoch, tip, payee, recipient, signer=None):
    """Authorize paid mining before computation starts; gift mining needs no recipient key."""
    if tip == 0:
        return b''
    if signer is None or signer.address.lower() != recipient.lower():
        raise Refused('tip_not_authorized', 'A relay tip needs the recipient\'s own key on this machine. '
                      'Use a tip of zero or mine to an address whose key you hold.', field='recipient-key-file')
    from perp_reference.mining_tip import message
    return bytes(signer.sign_message(message(chain_id, bytes.fromhex(mine[2:]), epoch, tip,
                                             bytes.fromhex(payee[2:]))).signature)


SAID = [None]      # the code of the last `waiting` step, while nothing else has been printed since


def say(step, **fields):
    SAID[0] = None
    print(json.dumps(dict(step=step, **fields)), flush=True)


def selector(signature):
    return keccak(text=signature)[:4]


def private_directory(path):
    """Make the directory for saved values one that only this user can enter, or refuse it.

    A saved value gives the result by squaring, so before the commitment deadline the file is as secret as the
    result: another account that reads it can commit with its own payee and prove first. The directory is made
    with mode 0700. One that exists and that another account can enter, or that this user does not own, is
    refused; a file in it that others can read is closed to them. The computing program is started with a
    umask that makes its file 0600.
    """
    os.makedirs(path, mode=0o700, exist_ok=True)
    status = os.stat(path)
    if status.st_uid != os.getuid() or status.st_mode & 0o077:
        raise Refused('invalid_field', f'{path} can be entered by another account or is not this user\'s: the '
                      'saved values in it give the result, so the directory must be this user\'s with mode 0700',
                      field='dir', mode=oct(status.st_mode & 0o777))
    for entry in os.scandir(path):
        if entry.is_file(follow_symlinks=False) and entry.stat(follow_symlinks=False).st_mode & 0o077:
            os.chmod(entry.path, 0o600)


PRIVATE_UMASK = 0o077      # of the computing program: the file of saved values is made 0600


def as_hex(data):
    return '0x' + bytes(data).hex()


class Run:
    def __init__(self, args, *, checked_runtime=None, send_transaction=None, allow_recipient_sender=False):
        self.args = args
        self.send_transaction = send_transaction
        try:
            self.settings = load_chain_settings(args.settings)
        except InvalidChainSettings as error:
            raise Refused('invalid_field', str(error), field='settings')
        self.checked_runtime = checked_runtime
        self.admission = None      # what `sending_chains.admit` answered; None under a checked runtime
        if checked_runtime is not None:
            checked_runtime.verify(settings=self.settings, mine=args.mine)
        else:
            try:
                # `keep_mining.py --non-local-chain-id <the settings file's chain number>` is the one opt-in.
                self.admission = admit(self.settings, opt_in=getattr(args, 'non_local_chain_id', None))
            except NotAdmitted as refusal:
                raise Refused('not_a_local_chain', f'{refusal}: this program sends transactions on the local '
                              'chain on this machine or on a chain with a checked configuration',
                              field='settings')
        self.before_keys()
        self.mine = self.address('mine', args.mine)
        self.recipient = self.address('recipient', args.recipient)
        # The rule the relayer and the liquidator keep: a plain file of this user's, mode 0600, one link, and
        # no symbolic link followed.
        from perp_services.private_keys import ClientError, external_signer
        try:
            self.account = external_signer(args.sending_key_file)
        except ClientError as error:
            raise Refused('invalid_field', f'the sending key file cannot be used: {error}',
                          field='sending-key-file')
        if allow_recipient_sender and checked_runtime is None:
            raise Refused('invalid_field', 'the first-run sender opt-in requires the checked package runtime',
                          field='sending-key-file')
        if int(self.account.address, 16) == int(self.recipient, 16) and not allow_recipient_sender:
            raise Refused('invalid_field', 'the sending key is the recipient\'s: use a separate key to pay for transactions',
                          field='sending-key-file')
        try:
            transport = (lambda url: checked_runtime.transport(url, guard=self.runtime_guard)) if checked_runtime is not None else http_rpc
            self.comparison = EndpointComparison(self.settings, transport=transport)
        except (ComparisonError, ChainViewError, OSError) as error:
            raise Refused('unavailable', f'the endpoints of the settings file cannot be used: {error}')
        self.rpcs = [transport(endpoint.url) for endpoint in self.settings.endpoints]
        self.tip, self.payee = 0, ZERO_ADDRESS     # the terms inside the commitment: no relayer, so no tip
        self.started = None       # the epoch this program started itself, whose seed it then fixes
        self.seed_sent = None     # the epoch for which it has sent that second advance
        self.waits = {}           # (what for, epoch) -> this machine's clock when the derived wait is over

    def before_keys(self):
        """Refuse, after the chain is admitted and before any key file is read, what a driver of this run refuses
        of its own options. Nothing here."""

    def runtime_guard(self):
        context = getattr(self, 'checked_runtime', None)
        if context is not None:
            context.verify(settings=self.settings, mine=self.mine)

    @staticmethod
    def address(field, text):
        if len(text) != 42 or not text.startswith('0x'):
            raise Refused('invalid_field', 'an address is 0x and 40 hex digits', field=field)
        try:
            return as_hex(bytes.fromhex(text[2:]))
        except ValueError:
            raise Refused('invalid_field', 'an address is 0x and 40 hex digits', field=field)

    # ------------------------------------------------------------------ reads, compared across the endpoints

    def read(self, calls, wait=True):
        """Answer `(signature, argument types, arguments, return types)` calls of the mine, or `(..., to)` of
        another contract, all at the latest block every endpoint has. Returns the decoded answers and the block.

        While the endpoints disagree nothing is believed: with `wait` the program says so and asks again at the
        next block, without it the refusal is raised.
        """
        reads = [('eth_call', [{'to': (call[4] if len(call) > 4 else self.mine),
                                'data': as_hex(selector(call[0]) + encode(call[1], call[2]))}]) for call in calls]
        while True:
            try:
                answer = self.comparison.latest(reads)
                return [decode(call[3], bytes.fromhex(value[2:])) for call, value in zip(calls, answer.values)], answer
            except Refusal as refusal:
                if not wait:
                    raise
                self.waiting(refusal.code, 'next_block', str(refusal))
            except (ChainViewError, ValueError, OSError) as error:
                if not wait:
                    raise EndpointsDisagree(f'the endpoints gave no answer from one block: {error}')
                self.waiting('unavailable', 'next_block', f'no answer from one block: {type(error).__name__}')
            self.pause()

    def call(self, signature, types=(), values=(), returns=(), to=None, wait=True):
        return self.read([(signature, list(types), list(values), list(returns), to or self.mine)], wait)[0][0]

    def latest(self, wait=True):
        """The latest epoch as the mine reports it, with the timestamp of the block the answer is from."""
        (answer,), block = self.read([('latest()', [], [], LATEST)], wait)
        number, seed, start, commit_deadline, proof_deadline, state, due = answer
        return dict(number=number, seed=as_hex(seed), start=start, commit_deadline=commit_deadline,
                    proof_deadline=proof_deadline, state=state, due=due, block_number=block.block_number,
                    block_timestamp=block.block_timestamp)

    def identity(self, number):
        """What the work of epoch `number` depends on: the starting block, its hash, and the seed.

        The hash is asked of every endpoint and believed only if all give the same one.
        """
        while True:
            start_block, _, _, _, _, _, seed, _, _, _ = self.call('epoch(uint256)', ['uint256'], [number], EPOCH)
            try:
                headers = [rpc('eth_getBlockByNumber', [hex(start_block), False]) for rpc in self.rpcs]
            except (RpcError, OSError):
                headers = [None]
            hashes = {header and header['hash'] for header in headers}
            if len(hashes) == 1 and None not in hashes:
                return dict(start_block=start_block, start_block_hash=hashes.pop(), seed=as_hex(seed))
            self.waiting('endpoints_disagree', 'next_block', f'the endpoints differ on block {start_block}')
            self.pause()

    # ------------------------------------------------------------------ waiting

    def clock(self):
        return time.time()

    def pause(self):
        time.sleep(self.args.poll_seconds)

    def waiting(self, code, try_again, detail, **fields):
        """Say once what the program is waiting for; it says it again only after something else was said."""
        if SAID[0] != code:
            say('waiting', code=code, try_again=try_again, detail=detail, sent='nothing_sent', **fields)
            SAID[0] = code

    def wait_over(self, what, epoch):
        """Whether the wait derived for this recipient and epoch, counted from the first look, is over."""
        if (what, epoch) not in self.waits:
            wait = self.settings.miner
            rule = self.rule('wait-rule', '--recipient', self.recipient, '--epoch', str(epoch),
                             '--least', str(wait.start_wait_seconds_min), '--most', str(wait.start_wait_seconds_max))
            self.waits[what, epoch] = self.clock() + rule['wait_seconds']
            say('wait', before=what, epoch=epoch, wait_seconds=rule['wait_seconds'])
        return self.clock() >= self.waits[what, epoch]

    # ------------------------------------------------------------------ the computing program

    def rule(self, command, *arguments):
        """One of the computing program's rules that answers from its arguments alone."""
        self.runtime_guard()
        done = subprocess.run([str(self.args.computer), command, *arguments], capture_output=True, text=True)
        if done.returncode:
            raise Refused('unavailable', f'the computing program did not answer {command}: {done.stdout.strip()}')
        return json.loads(done.stdout)

    def statement(self, number, seed):
        fixed = self.fixed
        return ['--chain-id', str(self.settings.chain_id), '--mine', self.mine, '--modulus', fixed['modulus'],
                '--squarings', str(fixed['squarings']), '--rounds', str(fixed['rounds']), '--epoch', str(number),
                '--seed', seed, '--recipient', self.recipient, '--dir', str(self.args.dir),
                '--tip', str(self.tip), '--payee', self.payee,
                *(['--spacing', str(self.args.spacing)] if self.args.spacing else []),
                *(['--digit-bits', str(self.args.digit_bits)] if self.args.digit_bits else [])]

    def computation_lines(self, process, check):
        """Keep a service's chain check live while its native worker prints nothing."""
        if check is None:
            yield from process.stdout
            return
        pending = b''
        with selectors.DefaultSelector() as ready:
            ready.register(process.stdout, selectors.EVENT_READ)
            while True:
                check()
                if not ready.select(self.args.poll_seconds):
                    continue
                chunk = os.read(process.stdout.fileno(), 65536)
                if not chunk:
                    if pending:
                        yield pending.decode()
                    return
                pending += chunk
                while b'\n' in pending:
                    line, pending = pending.split(b'\n', 1)
                    yield line.decode()

    def compute(self, number, seed, *, observe=None, check=None):
        """Compute and commit: the computing program's steps are printed as it prints them. Returns its `result`."""
        self.runtime_guard()
        self.tip_authorization = authorize_tip(self.settings.chain_id, self.mine, number, self.tip, self.payee,
                                               self.recipient, getattr(self, 'recipient_signer', None))
        private_directory(self.args.dir)
        process = subprocess.Popen([str(self.args.computer), 'run', *self.statement(number, seed)],
                                   stdout=subprocess.PIPE, text=True, umask=PRIVATE_UMASK)
        result = None
        # Observe the existing callback sites; never sample a decision clock.
        guard_calls, guard_seconds = 0, 0.0
        def measured_check():
            nonlocal guard_calls, guard_seconds
            began = observation_monotonic()
            try:
                return check()
            finally:
                guard_calls += 1
                guard_seconds += observation_monotonic() - began
        try:
            for line in self.computation_lines(process, measured_check if check is not None else None):
                step = json.loads(line)
                if observe is not None:
                    observe(step)
                if step['step'] == 'result':
                    result = step
                if step['step'] != 'done':
                    say(**step)
        except BaseException:
            # A durable service record must not fail while its unrecorded worker
            # keeps running. This process belongs to this computation alone.
            if process.poll() is None:
                process.kill()
            process.wait()
            raise
        began = observation_monotonic()
        status = process.wait()
        wait_seconds = observation_monotonic() - began
        say('compute_path_timing', native_pid=process.pid, native_status=status,
            result_received=result is not None, guard_check_calls=guard_calls,
            guard_check_seconds=guard_seconds, process_wait_seconds=wait_seconds,
            timing_perturbation=True)
        if status or result is None:
            raise SystemExit(process.returncode or 1)      # its `refused` or `failed` line is already printed
        return result

    def ask_for_proof(self, number, seed, commit_deadline, boundary):
        """Ask the computing program for the result and the proof. Its release rule decides, on what the
        comparison of endpoints found and on this machine's clock, which it reads itself. Returns the steps it
        printed, none of which this program prints: after a release they hold the result."""
        reports = []
        settled = self.settings.settled
        if settled.rule == 'chain_tag':
            if (not boundary.passed or boundary.settled_rule != settled.rule or boundary.settled_tag != settled.tag
                    or len(boundary.certified_bounds) != boundary.endpoints
                    or any(bound is None or bound.number < boundary.block_number
                           for bound in boundary.certified_bounds)):
                raise Refused('unavailable', 'the proof boundary has no complete canonical tag certification')
            rule = ['--settled-tag', settled.tag]
            for bound in boundary.certified_bounds:
                reports += ['--tag-boundary-report',
                            f'{boundary.block_number}:{boundary.block_hash}:{boundary.block_timestamp}:{bound.number}']
        elif boundary.block_number is not None:
            # The comparison showed every endpoint the same block, settled: each endpoint's latest block is at
            # least `blocks - 1` above it.
            report = (f'{boundary.block_number}:{boundary.block_hash}:{boundary.block_timestamp}:'
                      f'{boundary.block_number + settled.blocks - 1}')
            reports = [option for _ in range(boundary.endpoints) for option in ('--boundary-report', report)]
            rule = ['--settled-blocks', str(settled.blocks)]
        else:
            rule = ['--settled-blocks', str(settled.blocks)]
        trusted = ['--trusted-endpoint', 'yes'] if self.settings.endpoints[0].trusted else []
        self.runtime_guard()
        done = subprocess.run([str(self.args.computer), 'prove', *self.statement(number, seed),
                               '--commit-deadline', str(commit_deadline),
                               *rule, *reports, *trusted],
                              capture_output=True, text=True, umask=PRIVATE_UMASK)
        steps = {step['step']: step for step in map(json.loads, done.stdout.splitlines())}
        if 'failed' in steps:
            raise Refused('unavailable', f'the computing program failed: {steps["failed"]["what"]}')
        return steps

    # ------------------------------------------------------------------ transactions of the sending key

    def send(self, action, signature, types=(), values=(), until=None):
        """Send one transaction to the mine and wait for it. Returns its receipt; None when the chain has not
        shown one, and then the outcome is unknown and `self.unconfirmed` holds the transaction's hash. A call
        the chain would refuse is not sent: the run ends with the mine's reason.

        The receipt is waited for `--receipt-seconds`; when none has come the program says so, as sent with an
        unknown outcome, and goes on waiting until the clock reaches `until`, the deadline after which the
        transaction is of no use. A hand-over to which no answer came is not "nothing sent": the endpoint may
        hold the transaction, which is then waited for by the hash computed here."""
        self.runtime_guard()
        data = as_hex(selector(signature) + encode(list(types), list(values)))
        sender, rpc = self.account.address, self.rpcs[0]
        try:
            gas = int(rpc('eth_estimateGas', [{'from': sender, 'to': self.mine, 'data': data}, 'pending']), 16)
        except RpcError as error:
            reason = error.args[0].get('data') if error.args and type(error.args[0]) is dict else None
            reason = reason if type(reason) is str else '0x'
            code = REFUSALS.get(bytes.fromhex(reason[2:10]) if len(reason) >= 10 else b'', 'refused_in_simulation')
            raise Refused(code, f'the mine would refuse {action}', action=action, reason=reason[:10])
        if getattr(self, 'send_transaction', None) is not None:
            # The admitted installed client owns its explicit replacement
            # policy. Pass this run's sending account and unchanged call; its
            # sender checks funding, deadlines and all uncertain bid hashes.
            transaction, receipt = self.send_transaction(self.account, action, self.mine, data,
                2 * gas + 200_000, 2 * int(rpc('eth_gasPrice', []), 16), until)
            self.unconfirmed = transaction if receipt is None else None
            say('sent', action=action, transaction=transaction,
                block_number=int(receipt['blockNumber'], 16) if receipt else None,
                code=('executed' if receipt['status'] == '0x1' else 'refused_on_chain') if receipt else 'sent_unconfirmed',
                sent='sent_known' if receipt else 'sent_unknown', waited_for_until=until)
            return receipt
        signed = self.account.sign_transaction(dict(
            to=bytes.fromhex(self.mine[2:]), data=data, value=0, chainId=self.settings.chain_id,
            nonce=int(rpc('eth_getTransactionCount', [sender, 'pending']), 16),
            gas=2 * gas + 200_000, gasPrice=2 * int(rpc('eth_gasPrice', []), 16)))
        raw, transaction, problems, no_answer = as_hex(signed.raw_transaction), None, [], False
        for endpoint in self.rpcs:      # the first endpoint that takes it
            try:
                transaction = endpoint('eth_sendRawTransaction', [raw])
                break
            except RpcError as error:   # the endpoint answered, and refused it
                problems.append(str(error))
            except OSError as error:    # no answer: the endpoint may hold it
                no_answer = True
                problems.append(str(error))
        if transaction is None:
            if not no_answer:
                raise Refused('unavailable', f'no endpoint took the transaction: {problems}', action=action)
            transaction = as_hex(signed.hash)
        self.unconfirmed = None
        end, told = self.clock() + self.args.receipt_seconds, False
        while True:
            try:
                receipt = rpc('eth_getTransactionReceipt', [transaction])
            except (RpcError, OSError):
                receipt = None
            if receipt is not None:
                executed = receipt['status'] == '0x1'
                say('sent', action=action, transaction=transaction, block_number=int(receipt['blockNumber'], 16),
                    code='executed' if executed else 'refused_on_chain', sent='sent_known')
                return receipt
            now = self.clock()
            if now >= end and not told:
                told = True
                say('sent', action=action, transaction=transaction, block_number=None, code='sent_unconfirmed',
                    sent='sent_unknown', waited_for_until=until)
            if now >= max(end, until or 0):
                break
            self.pause()
        self.unconfirmed = transaction
        return None

    def unknown(self, what):
        """The refusal that ends a run whose last transaction the chain has not shown: sent, outcome unknown."""
        return Refused('sent_unconfirmed', f'{what}, and the chain has shown no receipt of the transaction that '
                       'was sent for it: its outcome is not known', sent='sent_unknown',
                       transaction=self.unconfirmed)

    # ------------------------------------------------------------------ starting an epoch and fixing its seed

    def tend(self):
        """One look at the latest epoch, and at most one `advance()` if the rules of
        decentralized-operation.md, section 4.1 say this miner sends one. Returns what `latest()` reported."""
        latest = self.latest()
        number = latest['number']
        if latest['due'] == START_EPOCH:
            # A start is due and nothing has started: wait this recipient's derived seconds, then start it.
            if self.wait_over('start', number + 1):
                receipt = self.send('advance', 'advance()')
                topics = [log['topics'] for log in (receipt or {}).get('logs', ())]
                if any(bytes.fromhex(topic[0][2:]) == EPOCH_STARTED and int(topic[1], 16) == number + 1
                       for topic in topics):
                    self.started = number + 1
        elif latest['state'] == SEED_PENDING:
            if self.started == number and self.seed_sent != number:
                # This address started the epoch: it sends advance() again, for the next block.
                self.seed_sent = number
                self.send('advance', 'advance()')
            elif self.wait_over('seed', number) and latest['due'] == FIX_SEED:
                # Still without a seed after this miner's own derived wait.
                self.send('advance', 'advance()')
        return latest

    # ------------------------------------------------------------------ one epoch

    def run(self):
        self.begin()
        while self.epoch() is AGAIN:
            pass
        say('done')

    def begin(self):
        """Read the mine's interface version, refuse another one, and read what never changes."""
        version, = self.call('INTERFACE_VERSION()', returns=['uint256'])
        if version != INTERFACE_VERSION:
            raise Refused('version_mismatch', f'the mine has interface version {version}; this program was built '
                          f'for version {INTERFACE_VERSION}', interface_version=version, built_for=INTERFACE_VERSION)
        (modulus,), (squarings,), (rounds,), (token,) = self.read([
            ('modulus()', [], [], ['bytes']), ('squarings()', [], [], ['uint256']),
            ('primalityRounds()', [], [], ['uint256']), ('token()', [], [], ['address'])])[0]
        self.fixed = dict(modulus=as_hex(modulus), squarings=squarings, rounds=rounds)
        self.token = token
        say('mine', interface_version=version, chain_id=self.settings.chain_id, mine=self.mine, token=token,
            recipient=self.recipient, sender=self.account.address, endpoints=len(self.rpcs),
            answers=self.comparison.label, recipient_key_loaded=getattr(self, 'recipient_signer', None) is not None)

    def epoch(self):
        # An epoch to work in: started and seeded by whoever does it first, this miner included.
        while True:
            latest = self.tend()
            if latest['state'] == WORK_WINDOW:
                break
            self.pause()
        number = latest['number']
        commit_deadline, proof_deadline = latest['commit_deadline'], latest['proof_deadline']
        identity = self.identity(number)
        say('seed', epoch=number, **identity, commit_deadline=commit_deadline, proof_deadline=proof_deadline)
        if identity['seed'] == ZERO_WORD:
            return AGAIN      # the epoch was replaced between two reads

        result = self.compute(number, identity['seed'])
        if self.seed_changed(number, identity, result):
            return AGAIN
        membership = self.commit(number, identity, result, commit_deadline)
        if membership is AGAIN:
            return AGAIN

        released = self.release(number, identity, commit_deadline, proof_deadline)
        # When the next epoch's start is due it is sent as advance(), never carried by a single prove,
        # whose refusal would undo the start.
        while True:
            latest = self.tend()
            if latest['due'] != START_EPOCH and not (self.started == latest['number'] != self.seed_sent):
                break
            self.pause()
        if self.seed_changed(number, identity, result):
            return AGAIN
        proof = (number, self.recipient, bytes.fromhex(released['release']['y'][2:]),
                 bytes.fromhex(released['proof']['pi'][2:]), released['prime']['hint'], self.tip, self.payee,
                 *membership, self.tip_authorization)
        del released
        receipt = self.send('prove', f'prove({PROOF})', [PROOF], [proof], until=proof_deadline)
        state, tip, paid_to = self.call('claim(uint256,address)', ['uint256', 'address'], [number, self.recipient],
                                        ['uint8', 'uint256', 'address'])
        if state == 0:
            if receipt is None:
                raise self.unknown('the mine holds no verified claim for the recipient')
            raise Refused('proof_invalid', 'the mine holds no verified claim for the recipient', sent='sent_known')
        say('proved', epoch=number, recipient=self.recipient, tip=str(tip), paid_to=paid_to)

        # Anyone may collect once the proof deadline has passed.
        while True:
            (final, reward), = self.read([('rewardOf(uint256)', ['uint256'], [number], ['bool', 'uint256'])])[0]
            if final:
                break
            self.waiting('epoch_not_final', 'next_block', 'the proof deadline has not passed',
                         try_again_at=proof_deadline)
            self.pause()
        receipt = self.send('collect', 'collect(uint256,address)', ['uint256', 'address'], [number, self.recipient])
        paid = [decode(['uint256', 'uint256', 'address'], bytes.fromhex(log['data'][2:]))[1]
                for log in (receipt or {}).get('logs', ()) if bytes.fromhex(log['topics'][0][2:]) == COLLECTED]
        (state, _, _), (balance,) = self.read([
            ('claim(uint256,address)', ['uint256', 'address'], [number, self.recipient],
             ['uint8', 'uint256', 'address']),
            ('balanceOf(address)', ['address'], [self.recipient], ['uint256'], self.token)])[0]
        if state != 2:
            if receipt is None:
                raise self.unknown('the reward is not collected')
            raise Refused('refused_on_chain', 'the reward is not collected', sent='sent_known')
        say('collected', epoch=number, recipient=self.recipient, reward=str(reward),
            tip_paid=str(paid[0]) if paid else None, recipient_balance=str(balance))

    def commit(self, number, identity, result, commit_deadline):
        """Put the commitment on the chain and confirm it is there. Returns how a proof names it: whether it is
        under a root, the root, the position and the path; or AGAIN when the seed changed meanwhile."""
        receipt = self.send('record_commitment', 'recordCommitment(uint256,bytes32)', ['uint256', 'bytes32'],
                            [number, bytes.fromhex(result['commitment'][2:])], until=commit_deadline)
        recorded, = self.call('commitmentRecorded(uint256,bytes32)', ['uint256', 'bytes32'],
                              [number, bytes.fromhex(result['commitment'][2:])], ['bool'])
        if not recorded:
            if self.seed_changed(number, identity, result):
                return AGAIN
            if receipt is None:
                raise self.unknown('the commitment is not on the chain')
            raise Refused('commitment_missing', 'the commitment is not on the chain', sent='sent_known')
        say('committed', epoch=number, commitment=result['commitment'], tip=str(self.tip), payee=self.payee,
            under_root=False)
        return NOT_UNDER_A_ROOT

    def seed_changed(self, number, identity, result):
        """Check the starting block and the seed against the chain again. If either changed, say so and discard
        the saved values that belong to the old seed."""
        now = self.identity(number)
        if now == identity:
            return False
        discarded = result['saved_values_file']
        try:
            os.unlink(discarded)
        except FileNotFoundError:
            discarded = None
        say('seed_changed', epoch=number, old_start_block=identity['start_block'],
            old_start_block_hash=identity['start_block_hash'], old_seed=identity['seed'],
            start_block=now['start_block'] or None,
            start_block_hash=now['start_block_hash'] if now['start_block'] else None,
            seed=None if now['seed'] == ZERO_WORD else now['seed'], discarded_saved_values_file=discarded)
        return True

    def release(self, number, identity, commit_deadline, proof_deadline):
        """Wait until the release rule gives the result and the proof; return the computing program's steps.

        Nothing is asked of the computing program until the comparison of endpoints has answered, and nothing it
        answers is printed. The run ends when the proof window has closed with nothing released.
        """
        while True:
            try:
                chain_time = self.latest(wait=False)['block_timestamp']
                boundary = self.comparison.deadline_passed(commit_deadline)
            except Refusal as refusal:
                chain_time, boundary = None, None
                self.waiting(refusal.code, 'when_endpoints_change' if refusal.code == 'endpoint_not_trusted'
                             else 'next_block', str(refusal), released=False)
            except (ChainViewError, OSError) as error:
                chain_time, boundary = None, None
                self.waiting('unavailable', 'next_block', f'no answer from one block: {type(error).__name__}',
                             released=False)
            if boundary is not None and not boundary.passed:
                self.waiting('deadline_not_reached', 'next_block', 'no settled block is dated at or after the '
                             'commitment deadline', released=False, try_again_at=commit_deadline)
            elif boundary is not None:
                steps = self.ask_for_proof(number, identity['seed'], commit_deadline, boundary)
                if 'release' in steps and 'proof' in steps:
                    held = steps['release']
                    certification = {} if self.settings.settled.rule == 'block_count' else dict(
                        settled_rule=dict(rule=boundary.settled_rule, tag=boundary.settled_tag),
                        certified_bounds=[dict(number=bound.number, hash=bound.hash)
                                          for bound in boundary.certified_bounds])
                    say('released', epoch=number, commit_deadline=commit_deadline, clock=held['clock'],
                        boundary_block=held['boundary_block'], boundary_hash=held['boundary_hash'],
                        boundary_timestamp=held['boundary_timestamp'], endpoints=held['endpoints'],
                        answers=boundary.label, **certification)
                    return steps
                refusal = steps.get('refused') or dict(code='unavailable', try_again='next_block', detail='')
                self.waiting(refusal['code'], refusal.get('try_again'), refusal['detail'], released=False,
                             try_again_at=refusal.get('try_again_at'))
            # By the chain's time where the endpoints agree on it, and by this machine's clock in any case.
            if (chain_time or 0) >= proof_deadline or self.clock() >= proof_deadline:
                raise Refused('outside_proof_window', 'the proof window closed before the release rule allowed a '
                              'proof; none was sent', epoch=number, proof_deadline=proof_deadline)
            self.pause()


def options(description):
    """The command line of a miner on a chain; `keep_mining.py` adds its own options to it."""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--settings', required=True, help='the settings file of the chain')
    parser.add_argument('--mine', required=True, help='the address of the mine')
    parser.add_argument('--recipient', required=True, help='the address the coins are mined for; no key of it is used')
    parser.add_argument('--sending-key-file', required=True,
                        help='a file holding the key of the address that pays for the transactions')
    parser.add_argument('--dir', required=True, help='the directory for saved values')
    parser.add_argument('--computer', default=COMPUTER, help='the computing program (default: perp_miner/build)')
    parser.add_argument('--spacing', type=int, help='squarings between saved values (the computing program\'s)')
    parser.add_argument('--digit-bits', type=int, help='digit width of the proof (the computing program\'s)')
    parser.add_argument('--poll-seconds', type=float, default=1.0, help='how often the chain is looked at')
    return parser


def main(argv=None):
    parser = options(__doc__.splitlines()[0])
    parser.add_argument('--receipt-seconds', type=float, default=60.0, help='how long a transaction is waited for')
    args = parser.parse_args(argv)
    try:
        Run(args).run()
    except Refused as refusal:
        say('refused', **refusal.fields)
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())
