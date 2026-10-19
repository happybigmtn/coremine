#!/usr/bin/env python3
"""The reference aggregator: it records many miners' commitments in one transaction with `recordLeaves`.

    python -B perp_services/aggregator.py --settings <chain settings file> --mine 0x<mine> --policy <policy file> \\
        --sending-key-file <file> --port <port>

An aggregator is any party that does this (docs/specs/prrp/relayer-and-services.md, section 3). The mine does
not know it: anyone starts one, with no permission step, and a second one beside this one is as good. It cannot
approve or reject work; it can fail to deliver, and what it answers is advisory. A miner decides from the chain
whether its commitment is recorded, and rebuilds its own position and path from the `LeavesRecorded` event.

What it is given is a commitment for a stated epoch and the declared tip and payee, which it cannot check. It
refuses a submission that carries anything else: the work fingerprint or the result would be the means to take
the reward. It answers at once, from what its own loop last read from the chain.

Three calls over HTTP, each answered with one JSON object that carries a stable code and whether anything was
sent (docs/specs/prrp/interfaces.md, section 4):

    GET  /terms                          the bounds, the schedule, both cutoffs, the payee, the epoch running
    POST /commitments                    {"epoch", "commitment", "tip", "payee"}: accepted, or refused and why
    GET  /commitments/<epoch>/<0x...>    held, or recorded with the transaction, the root, the position and path

The policy file, without which it does not start:

    {"payee": "0x...",                    the address a miner names to pay this aggregator its relay tip
     "named_payee_required": false,       whether a submission must declare that payee
     "smallest_tip": "0",                 the smallest declared tip it accepts, in token base units
     "starts_epochs": true,               whether it sends advance() when a start is due and nothing has started
     "intake": {"max_total_bytes": ..., "max_total_count": ..., "max_per_source": ...},      for each epoch
     "schedule": {"posting_interval_seconds": ..., "intake_cutoff_seconds": ..., "fallback_cutoff_seconds": ...}}

It posts what it holds every `posting_interval_seconds` after the start of the epoch, and a last time at the
intake cutoff, `intake_cutoff_seconds` before the commitment deadline, after which it accepts nothing for the
epoch. The fallback cutoff, `fallback_cutoff_seconds` before the deadline, is the latest time at which a miner
whose commitment is not yet on chain should record it another way. The intake is bounded by total bytes, total
count and count for each source, a source being the network address a submission arrives from. It is never
bounded for each recipient: a commitment is unauthenticated, so an outsider could fill a victim's allowance.

A recording never starts an epoch: one that would have to is refused by the mine and undone. When a start is
due and nothing has started the aggregator sends `advance()` first, and its `recordLeaves`, in a later block,
fixes the waiting seed and records. Whether a posting stands is read from the chain at every look; a list
whose root the chain no longer shows is posted again.

A transaction that was handed to the node, or may have been, is held by its hash until the chain shows what
became of it: it is reported as sent with an unknown outcome, and nothing is sent in its place while the node
still shows it. It is sent again only when the node shows neither a receipt nor the transaction. Nothing here
replaces a pending transaction at a higher price.

A request is served only when it names this machine as its host, carries no `Origin` (a browser page sends one;
no miner does), and, for a submission, declares `Content-Type: application/json` and a length in decimal digits.

LOCAL CHAINS ONLY. The program refuses a settings file whose chain number is not a local one or whose endpoints
are not on this machine, before it reads the key file or opens a connection, and it listens on loopback only.
Research code that nobody has reviewed; running it authorizes no deployment and no use of capital.
"""
import argparse
from http.server import ThreadingHTTPServer
import json
import sys
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from eth_abi import decode, encode
from eth_account import Account
from eth_utils import keccak, to_checksum_address
from perp_services.chain_settings import InvalidChainSettings, load_chain_settings
from perp_services.chain_view import LOCAL_CHAIN_IDS, ChainViewError, RpcError, http_rpc
from perp_services.endpoint_comparison import ComparisonError, EndpointComparison
from perp_services.request_deadline import DeadlineHandler

INTERFACE_VERSION = 2      # the mine's interface version this program was built for
LOCAL_HOSTS = frozenset({'127.0.0.1', 'localhost', '::1'})
LISTEN_ON = '127.0.0.1'
LARGEST_BODY = 1_024       # bytes of one submission; a longer one is not read
REQUEST_SECONDS = 10       # how long one connection may take to send its request
MOST_CONNECTIONS = 64      # connections served at one time; one more is closed unanswered
NOTHING_SENT, SENT_KNOWN, SENT_UNKNOWN = 'nothing_sent', 'sent_known', 'sent_unknown'

# The mine's states and the steps of advance, as `latest()` reports them.
NOT_STARTED, SEED_PENDING, WORK_WINDOW, PROOF_WINDOW, FINAL, VOID = range(6)
STATES = ('not_started', 'seed_pending', 'work_window', 'proof_window', 'final', 'void')
NOTHING, FIX_SEED, START_EPOCH = range(3)
LATEST = ['uint256', 'bytes32', 'uint256', 'uint256', 'uint256', 'uint8', 'uint8']

# The mine's refusals of a recording by the code of docs/specs/prrp/interfaces.md, section 4.
REFUSALS = {keccak(text=signature)[:4]: code for signature, code in {
    'WorkWindowClosed(uint256,uint256)': 'work_window_closed',
    'SeedNotAvailable(uint256)': 'seed_not_available',
    'EpochNotStarted(uint256)': 'seed_not_available',
    'EpochVoid(uint256)': 'epoch_void',
}.items()}


class Refused(Exception):
    """The program does not start, or a submission is not taken. `sent` is the field of interfaces.md, section 4."""

    def __init__(self, code, detail, **fields):
        super().__init__(detail)
        self.fields = dict(code=code, detail=detail, sent=NOTHING_SENT, **fields)


PRINTING = threading.Lock()


def say(step, **fields):
    with PRINTING:
        print(json.dumps(dict(step=step, **fields)), flush=True)


def selector(signature):
    return keccak(text=signature)[:4]


def as_hex(data):
    return '0x' + bytes(data).hex()


def address(field, text):
    if type(text) is not str or len(text) != 42 or not text.startswith('0x'):
        raise Refused('invalid_field', 'an address is 0x and 40 hex digits', field=field)
    try:
        return to_checksum_address(bytes.fromhex(text[2:]))
    except ValueError:
        raise Refused('invalid_field', 'an address is 0x and 40 hex digits', field=field)


def whole(field, value, least=0):
    if type(value) is not int or value < least:
        raise Refused('invalid_field', f'a whole number, at least {least}', field=field)
    return value


def amount(field, text):
    """Token base units, written as decimal digits in a string so that no reader rounds them."""
    if type(text) is not str or not text.isascii() or not text.isdigit() or len(text) > 78:
        raise Refused('invalid_field', 'an amount is a string of decimal digits', field=field)
    return int(text)


def load_policy(path):
    """The policy file. Every entry is required: the aggregator chooses no bound and no schedule for its
    operator."""
    try:
        policy = json.loads(Path(path).read_text())
    except (OSError, ValueError) as error:
        raise Refused('invalid_field', f'the policy file cannot be read: {type(error).__name__}', field='policy')
    try:
        intake, schedule = policy['intake'], policy['schedule']
        if type(policy['named_payee_required']) is not bool or type(policy['starts_epochs']) is not bool:
            raise Refused('invalid_field', 'true or false', field='policy')
        read = dict(
            payee=address('policy.payee', policy['payee']), named_payee_required=policy['named_payee_required'],
            smallest_tip=amount('policy.smallest_tip', policy['smallest_tip']), starts_epochs=policy['starts_epochs'],
            total_bytes=whole('policy.intake.max_total_bytes', intake['max_total_bytes'], 1),
            total_count=whole('policy.intake.max_total_count', intake['max_total_count'], 1),
            per_source=whole('policy.intake.max_per_source', intake['max_per_source'], 1),
            interval=whole('policy.schedule.posting_interval_seconds', schedule['posting_interval_seconds'], 1),
            intake_cutoff=whole('policy.schedule.intake_cutoff_seconds', schedule['intake_cutoff_seconds'], 1),
            fallback_cutoff=whole('policy.schedule.fallback_cutoff_seconds', schedule['fallback_cutoff_seconds'], 1))
    except (KeyError, TypeError) as error:
        raise Refused('invalid_field', f'the policy file lacks {error}', field='policy')
    if read['intake_cutoff'] <= read['fallback_cutoff']:
        # Otherwise a miner would be told to fall back before the last posting had been made.
        raise Refused('invalid_field', 'the intake cutoff must come before the fallback cutoff',
                      field='policy.schedule')
    return read


class Batch:
    """One list of commitments sent in one `recordLeaves`, in the order of the list. `transaction` is set from
    the moment the transaction is handed to the node; `block_number` once the chain shows it executed."""

    def __init__(self, commitments):
        self.commitments = commitments
        self.root = self.transaction = self.block_number = None


class Sent:
    """A transaction that was handed to the node, or may have been: its hash, and its receipt once there is one."""

    def __init__(self, transaction, receipt=None):
        self.transaction, self.receipt = transaction, receipt


class Intake:
    """What is held for one epoch: the commitments in the order they were accepted, and the counts the bounds
    are tested against."""

    def __init__(self, number, start=None):
        self.number = number
        self.start = start         # which start of the epoch the commitments were taken for
        self.waiting = []          # accepted and in no list sent yet
        self.batches = []          # lists sent, with what the chain said of each
        self.known = set()         # every commitment accepted for the epoch
        self.by_source = {}        # source -> count
        self.bytes = 0
        self.earlier = 0           # commitments taken for a start of the epoch that was replaced since
        self.points = 0            # how many points of the schedule have been served

    def count(self):
        """The commitments that stand against the bound on the count: those taken for the start that stands."""
        return len(self.known) - self.earlier

    def reached(self, policy):
        """The bounds of the whole intake that leave no room for one more commitment."""
        return [name for name, used in (('total_bytes', self.bytes), ('total_count', self.count()))
                if used >= policy[name]]


class Aggregator:
    def __init__(self, args):
        try:
            self.settings = load_chain_settings(args.settings)
        except InvalidChainSettings as error:
            raise Refused('invalid_field', str(error), field='settings')
        hosts = {urlsplit(endpoint.url).hostname for endpoint in self.settings.endpoints}
        if self.settings.chain_id not in LOCAL_CHAIN_IDS or not hosts <= LOCAL_HOSTS:
            raise Refused('not_a_local_chain',
                          f'chain {self.settings.chain_id} at {sorted(hosts)}: this program sends transactions '
                          'on a local chain on this machine and on no other', field='settings')
        self.args = args
        self.mine = address('mine', args.mine)
        self.policy = load_policy(args.policy)
        # The rule the relayer and the liquidator keep: a plain file of this user's, mode 0600, one link, and
        # no symbolic link followed.
        from perp_services.private_keys import ClientError, external_signer
        try:
            self.account = external_signer(args.sending_key_file)
        except ClientError as error:
            raise Refused('invalid_field', f'the sending key file cannot be used: {error}',
                          field='sending-key-file')
        try:
            self.comparison = EndpointComparison(self.settings)
        except (ComparisonError, ChainViewError, OSError) as error:
            raise Refused('unavailable', f'the endpoints of the settings file cannot be used: {error}')
        self.rpc = http_rpc(self.settings.endpoints[0].url)
        version, self.max_leaves = self.read([('INTERFACE_VERSION()', [], [], ['uint256']),
                                              ('maxLeaves()', [], [], ['uint256'])])[0]
        if version[0] != INTERFACE_VERSION:
            raise Refused('version_mismatch', f'the mine has interface version {version[0]}; this program was '
                          f'built for version {INTERFACE_VERSION}')
        self.max_leaves = self.max_leaves[0]
        if not self.max_leaves:
            raise Refused('unavailable', 'the mine\'s chain layer declares no largest list for recordLeaves, so '
                          'the mine refuses every list')
        self.lock = threading.Lock()
        self.view = None           # what the loop last read from the chain
        self.intakes = {}          # epoch number -> Intake
        self.advanced = {}         # epoch number -> the advance() this aggregator sent for its start
        self.told = set()

    # ------------------------------------------------------------------ reads

    def read(self, calls):
        """Answer `(signature, argument types, arguments, return types)` calls of the mine at the latest block
        every endpoint has. Returns the decoded answers and the block."""
        reads = [('eth_call', [{'to': self.mine, 'data': as_hex(selector(call[0]) + encode(call[1], call[2]))}])
                 for call in calls]
        answer = self.comparison.latest(reads)
        return [decode(call[3], bytes.fromhex(value[2:])) for call, value in zip(calls, answer.values)], answer

    def look(self):
        """The latest epoch as the mine reports it, with the block the answer is from."""
        (answer,), block = self.read([('latest()', [], [], LATEST)])
        number, seed, start, commit_deadline, _, state, due = answer
        start_block = number and self.read([('epoch(uint256)', ['uint256'], [number],
                                             ['uint64'] + ['uint256'] * 9)])[0][0][0]
        return dict(number=number, seed=seed, start=start, commit_deadline=commit_deadline, state=state, due=due,
                    start_block=start_block, block_number=block.block_number,
                    block_timestamp=block.block_timestamp)

    def now(self, view):
        """The later of the chain's time and this machine's clock: a cutoff is never read as further away than
        either says."""
        return max(view['block_timestamp'], int(time.time()))

    def cutoffs(self, view):
        deadline = view['commit_deadline']
        return deadline - self.policy['intake_cutoff'], deadline - self.policy['fallback_cutoff']

    def open(self, view):
        """Whether `view` shows an epoch that commitments can be taken for."""
        return view is not None and view['number'] > 0 and view['state'] in (SEED_PENDING, WORK_WINDOW)

    def points(self, view):
        """How many points of the schedule have come: one every interval after the start while the intake is
        open, and the last one at the intake cutoff."""
        now, (cutoff, _) = self.now(view), self.cutoffs(view)
        if now >= cutoff:
            return max(0, (cutoff - 1 - view['start']) // self.policy['interval']) + 1
        return max(0, (now - view['start']) // self.policy['interval'])

    def next_posting_at(self, view):
        now, (cutoff, _) = self.now(view), self.cutoffs(view)
        if now >= cutoff:
            return None
        following = view['start'] + ((now - view['start']) // self.policy['interval'] + 1) * self.policy['interval']
        return min(following, cutoff)

    # ------------------------------------------------------------------ the three calls

    def terms(self):
        policy = self.policy
        with self.lock:
            view, epoch, reached = self.view, None, []
            if self.open(view):
                intake = self.intakes.get(view['number']) or Intake(view['number'])
                intake_cutoff, fallback_cutoff = self.cutoffs(view)
                reached = intake.reached(policy)
                epoch = dict(number=view['number'], state=STATES[view['state']], start=view['start'],
                             commit_deadline=view['commit_deadline'], next_posting_at=self.next_posting_at(view),
                             intake_cutoff_at=intake_cutoff, fallback_cutoff_at=fallback_cutoff,
                             held=len(intake.known), posted=sum(len(batch.commitments) for batch in intake.batches
                                                                if batch.block_number is not None),
                             read_at_block=view['block_number'])
        return dict(
            code='terms', sent=NOTHING_SENT, service='aggregator', statement='the aggregator\'s own statement',
            chain_id=self.settings.chain_id, mine=self.mine, interface_version=INTERFACE_VERSION,
            sender=self.account.address, payee=policy['payee'], smallest_tip=str(policy['smallest_tip']),
            named_payee_required=policy['named_payee_required'], funds_gas_escrows=False,
            starts_epochs=policy['starts_epochs'], records_with='recordLeaves',
            largest_list=self.max_leaves,
            limits=dict(per='epoch', total_bytes=policy['total_bytes'], total_count=policy['total_count'],
                        per_source=policy['per_source'], per_recipient=None, reached=reached),
            schedule=dict(posting_interval_seconds=policy['interval'],
                          intake_cutoff_seconds=policy['intake_cutoff'],
                          fallback_cutoff_seconds=policy['fallback_cutoff']),
            epoch=epoch)

    def submit(self, body, source):
        """Take one submission from `source`, or refuse it. Nothing is asked of the chain here."""
        try:
            request = json.loads(body)
        except ValueError:
            raise Refused('invalid_field', 'the submission is not JSON', field='body')
        if type(request) is not dict:
            raise Refused('invalid_field', 'the submission is not a JSON object', field='body')
        for field in request:
            if field not in ('epoch', 'commitment', 'tip', 'payee'):
                raise Refused('invalid_field', 'a submission carries the epoch, the commitment and the declared '
                              'tip and payee, and nothing else: never the work fingerprint or the result',
                              field=field)
        for field in ('epoch', 'commitment', 'tip', 'payee'):
            if field not in request:
                raise Refused('invalid_field', 'missing', field=field)
        number, text = whole('epoch', request['epoch'], 1), request['commitment']
        tip, payee = amount('tip', request['tip']), address('payee', request['payee'])
        try:
            commitment = bytes.fromhex(text[2:]) if type(text) is str and text.startswith('0x') else b''
        except ValueError:
            commitment = b''
        if len(commitment) != 32:
            raise Refused('invalid_field', 'a commitment is 0x and 64 hex digits', field='commitment')
        policy, said = self.policy, dict(epoch=number, commitment=as_hex(commitment))
        with self.lock:
            view = self.view
            if not self.open(view) or view['number'] != number:
                raise Refused('work_window_closed', 'commitments are taken for the epoch whose work window is '
                              'open, as this aggregator last read it from the chain', **said,
                              epoch_running=view['number'] if self.open(view) else None)
            intake_cutoff, _ = self.cutoffs(view)
            if self.now(view) >= intake_cutoff:
                raise Refused('past_intake_cutoff', 'the intake cutoff of the epoch has passed', **said,
                              intake_cutoff_at=intake_cutoff)
            if tip < policy['smallest_tip']:
                raise Refused('relayer_declined', 'the declared tip is below this aggregator\'s smallest', **said,
                              smallest_tip=str(policy['smallest_tip']))
            if policy['named_payee_required'] and payee != policy['payee']:
                raise Refused('relayer_declined', 'this aggregator requires to be named as payee', **said,
                              payee=policy['payee'])
            intake = self.intakes.setdefault(number, Intake(number, started(view)))
            if commitment in intake.known:
                raise Refused('duplicate', 'this aggregator already holds the commitment', **said,
                              identifier=as_hex(commitment))
            if intake.by_source.get(source, 0) >= policy['per_source']:
                raise Refused('relayer_limit_reached', 'this source has reached the number of commitments taken '
                              'from one source for an epoch', **said, limit='per_source',
                              per_source=policy['per_source'])
            if intake.count() >= policy['total_count']:
                raise Refused('intake_full', 'the intake of the epoch has reached its count', **said,
                              limit='total_count')
            if intake.bytes + len(body) > policy['total_bytes']:
                raise Refused('intake_full', 'the intake of the epoch has reached its bytes', **said,
                              limit='total_bytes')
            intake.known.add(commitment)
            intake.waiting.append(commitment)
            intake.by_source[source] = intake.by_source.get(source, 0) + 1
            intake.bytes += len(body)
            return dict(code='accepted', sent=NOTHING_SENT, **said, next_posting_at=self.next_posting_at(view),
                        intake_cutoff_at=intake_cutoff, fallback_cutoff_at=self.cutoffs(view)[1])

    def status(self, number, commitment):
        """What this aggregator knows of one commitment. Advisory: the chain decides."""
        said = dict(epoch=number, commitment=as_hex(commitment))
        with self.lock:
            intake = self.intakes.get(number)
            if intake is None or commitment not in intake.known:
                return dict(code='unavailable', sent=NOTHING_SENT, detail='not held', **said)
            for batch in intake.batches:
                if commitment in batch.commitments and batch.transaction is not None:
                    position = batch.commitments.index(commitment)
                    return dict(code='executed' if batch.block_number is not None else 'sent_unconfirmed',
                                sent=SENT_KNOWN if batch.block_number is not None else SENT_UNKNOWN, **said,
                                transaction=batch.transaction, block_number=batch.block_number,
                                root=batch.root and as_hex(batch.root), position=position,
                                path=[as_hex(node) for node in path_in(batch.commitments, position)])
            return dict(code='accepted', sent=NOTHING_SENT, **said)

    # ------------------------------------------------------------------ the loop

    def once(self, *key):
        first = key not in self.told
        self.told.add(key)
        return first

    def turn(self):
        """One look at the chain: an `advance()` if a start is due, and the postings that are due."""
        view = self.look()
        with self.lock:
            self.view = view
            for number in [number for number in self.intakes if number < view['number'] - 1]:
                del self.intakes[number]
            held = self.intakes.get(view['number'])
            if held is not None and replaced(held.start, started(view)):
                # The epoch has another start than the one the commitments were taken for, so another seed. A
                # miner's commitment for the old seed proves nothing and it sends another: what was taken
                # before does not stand against the bounds any more. The lists already taken are still posted
                # again when the chain no longer shows them, since a commitment cannot be checked here.
                held.by_source, held.bytes, held.earlier = {}, 0, len(held.known)
                say('start_replaced', epoch=view['number'], earlier=held.earlier,
                    detail='the epoch has another start than the one its commitments were taken for; they no '
                           'longer count against the bounds of the intake')
            if held is not None:
                held.start = started(view)
        number = view['number']
        if view['due'] == START_EPOCH:
            # A recording that would have to start the epoch is refused and undone: the start is sent first,
            # by itself, and the recording follows in a later block.
            if self.policy['starts_epochs']:
                earlier = self.advanced.get(number + 1)
                # While the chain or the node still shows the advance() sent for this start, none is sent in
                # its place. One that neither shows (dropped, or in a block that was replaced) is sent again.
                if earlier is None or self.outcome(earlier) is None:
                    sent = self.send('advance', selector('advance()'), epoch=number + 1)
                    self.advanced.pop(number + 1, None)
                    if sent is not None and (sent.receipt is None or sent.receipt['status'] == '0x1'):
                        self.advanced[number + 1] = sent.transaction
            return
        intake = self.intakes.get(number)
        if intake is None or not self.open(view) or view['block_number'] <= view['start_block']:
            return
        self.settle(intake)
        self.confirm(intake)
        with self.lock:
            points = self.points(view)
            due = points > intake.points and bool(intake.waiting)
            again = any(batch.transaction is None for batch in intake.batches)
            if due:
                intake.batches += [Batch(intake.waiting[at:at + self.max_leaves])
                                   for at in range(0, len(intake.waiting), self.max_leaves)]
                intake.waiting = []
            intake.points = points
        if due or again:
            for batch in intake.batches:
                if batch.transaction is None:
                    self.post(intake, batch)

    def confirm(self, intake):
        """Read from the chain whether every list posted is still recorded; one that is not is posted again."""
        posted = [batch for batch in intake.batches if batch.block_number is not None]
        if not posted:
            return
        recorded = self.read([('rootRecorded(uint256,bytes32)', ['uint256', 'bytes32'], [intake.number, batch.root],
                               ['bool']) for batch in posted])[0]
        for batch, (stands,) in zip(posted, recorded):
            if not stands:
                say('posting_gone', epoch=intake.number, root=as_hex(batch.root), transaction=batch.transaction,
                    detail='the chain does not show the root recorded; the list is posted again')
                with self.lock:
                    batch.root = batch.transaction = batch.block_number = None

    def outcome(self, transaction):
        """What the chain shows of a transaction sent earlier: its receipt; 'pending' while the node shows the
        transaction and no receipt; None when it shows neither, so that nothing stands in the way of another."""
        receipt = self.rpc('eth_getTransactionReceipt', [transaction])
        if receipt is not None:
            return receipt
        return 'pending' if self.rpc('eth_getTransactionByHash', [transaction]) is not None else None

    def settle(self, intake):
        """Read what became of every list that was sent and not yet seen on the chain."""
        for batch in intake.batches:
            if batch.transaction is None or batch.block_number is not None:
                continue
            outcome = self.outcome(batch.transaction)
            if outcome == 'pending':
                continue
            if outcome is not None and outcome['status'] == '0x1':
                self.posted(intake, batch, outcome)
                continue
            say('posting_gone', epoch=intake.number, root=None, transaction=batch.transaction,
                detail='the node shows no such transaction; the list is posted again' if outcome is None
                else 'the chain refused the transaction; the list is posted again')
            with self.lock:
                batch.transaction = None

    def post(self, intake, batch):
        data = selector('recordLeaves(uint256,bytes32[])') + encode(['uint256', 'bytes32[]'],
                                                                    [intake.number, batch.commitments])
        sent = self.send('record_leaves', data, epoch=intake.number, commitments=len(batch.commitments))
        if sent is None:
            return
        if sent.receipt is None:
            # Handed to the node, outcome unknown: held by its hash, and not sent again while the node shows it.
            with self.lock:
                batch.transaction = sent.transaction
        elif sent.receipt['status'] == '0x1':
            self.posted(intake, batch, sent.receipt)

    def posted(self, intake, batch, receipt):
        root = next((log['topics'][2] for log in receipt['logs']
                     if log['topics'][0] == as_hex(keccak(text='LeavesRecorded(uint256,bytes32,bytes32[])'))), None)
        with self.lock:
            batch.root, batch.transaction = root and bytes.fromhex(root[2:]), receipt['transactionHash']
            batch.block_number = int(receipt['blockNumber'], 16)
        say('posted', epoch=intake.number, root=root, commitments=len(batch.commitments),
            transaction=batch.transaction, block_number=batch.block_number)

    def not_sent(self, action, error, said):
        reason = error.args[0].get('data') if error.args and type(error.args[0]) is dict else None
        reason = reason if type(reason) is str else '0x'
        code = REFUSALS.get(bytes.fromhex(reason[2:10]) if len(reason) >= 10 else b'', 'unavailable')
        if self.once(action, said.get('epoch'), code):
            say('not_sent', action=action, code=code, sent=NOTHING_SENT, detail=str(error)[:200], **said)

    def send(self, action, data, **said):
        """Send one transaction to the mine and wait for it. Returns None when nothing was sent: a call the chain
        would refuse is not sent. Otherwise a `Sent` with the transaction's hash, and its receipt if the chain
        showed one in time. From the moment the bytes are handed to the node the answer is never "nothing sent":
        a hand-over that fails on the way, or a receipt that cannot be read, leaves the outcome unknown."""
        sender, rpc = self.account.address, self.rpc
        try:
            gas = int(rpc('eth_estimateGas', [{'from': sender, 'to': self.mine, 'data': as_hex(data)}, 'pending']), 16)
            signed = self.account.sign_transaction(dict(
                to=bytes.fromhex(self.mine[2:]), data=as_hex(data), value=0, chainId=self.settings.chain_id,
                nonce=int(rpc('eth_getTransactionCount', [sender, 'pending']), 16),
                gas=gas * 5 // 4 + 100_000, gasPrice=2 * int(rpc('eth_gasPrice', []), 16)))
        except (RpcError, OSError) as error:
            self.not_sent(action, error, said)
            return None
        transaction = as_hex(signed.hash)        # known here, whatever becomes of the node's answer
        try:
            rpc('eth_sendRawTransaction', [as_hex(signed.raw_transaction)])
        except RpcError as error:
            self.not_sent(action, error, said)   # the node answered, and refused the transaction
            return None
        except OSError as error:
            say('sent', action=action, transaction=transaction, block_number=None, code='sent_unconfirmed',
                sent=SENT_UNKNOWN, detail=f'no answer to the hand-over: {error}'[:200], **said)
            return Sent(transaction)
        end = time.time() + self.args.receipt_seconds
        while time.time() < end:
            try:
                receipt = rpc('eth_getTransactionReceipt', [transaction])
            except (RpcError, OSError):
                receipt = None
            if receipt is not None:
                say('sent', action=action, transaction=transaction, block_number=int(receipt['blockNumber'], 16),
                    code='executed' if receipt['status'] == '0x1' else 'refused_on_chain', sent=SENT_KNOWN, **said)
                return Sent(transaction, receipt)
            time.sleep(self.args.poll_seconds)
        say('sent', action=action, transaction=transaction, block_number=None, code='sent_unconfirmed',
            sent=SENT_UNKNOWN, **said)
        return Sent(transaction)

    # ------------------------------------------------------------------ serving

    def serve(self):
        aggregator = self

        class Handler(DeadlineHandler):
            timeout = REQUEST_SECONDS      # of the socket: a connection that sends nothing does not hold a thread
            request_seconds = REQUEST_SECONDS      # of the whole request: nor does one that sends it byte by byte

            def local(self):
                """Refuse a request a miner on this machine would not make: one that names another host (a
                name made to resolve to this machine), or one sent by a page in a browser, which carries an
                `Origin`."""
                try:
                    host = urlsplit('//' + (self.headers.get('Host') or '')).hostname
                except ValueError:
                    host = None
                field = 'origin' if self.headers.get('Origin') is not None else None if host in LOCAL_HOSTS else 'host'
                if field is None:
                    return True
                self.answer(dict(code='invalid_field', sent=NOTHING_SENT, field=field,
                                 detail='this aggregator answers a program on this machine that names it by a '
                                        'loopback address, and no page in a browser'), 403)
                return False

            def answer(self, body, status=200):
                reply = json.dumps(body).encode()
                self.send_response(status)
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(reply)))
                self.end_headers()
                self.wfile.write(reply)

            def do_GET(self):
                self.received()
                if not self.local():
                    return
                try:
                    parts = self.path.strip('/').split('/')
                    if parts == ['terms']:
                        return self.answer(aggregator.terms())
                    if len(parts) == 3 and parts[0] == 'commitments' and parts[1].isdigit():
                        commitment = bytes.fromhex(parts[2].removeprefix('0x'))
                        return self.answer(aggregator.status(int(parts[1]), commitment))
                except ValueError:
                    pass
                self.answer(dict(code='invalid_field', sent=NOTHING_SENT, field='path'), 404)

            def do_POST(self):
                self.close_connection = True
                if not self.local():
                    return
                try:
                    if self.path.rstrip('/') != '/commitments':
                        return self.answer(dict(code='invalid_field', sent=NOTHING_SENT, field='path'), 404)
                    kind = (self.headers.get('Content-Type') or '').split(';')[0].strip().lower()
                    if kind != 'application/json':
                        # A page in a browser can send any other body to another origin without asking first.
                        raise Refused('invalid_field', 'a submission declares Content-Type: application/json',
                                      field='content-type')
                    declared = (self.headers.get('Content-Length') or '').strip()
                    if not declared.isascii() or not declared.isdigit() or len(declared) > 8:
                        raise Refused('invalid_field', 'Content-Length is a whole number in decimal digits',
                                      field='content-length')
                    length = int(declared)
                    if length > LARGEST_BODY:
                        raise Refused('invalid_field', f'a submission is at most {LARGEST_BODY} bytes', field='body')
                    try:
                        body = self.rfile.read(length)
                    except OSError:
                        return                   # the body did not come in time; the connection is closed
                    if len(body) < length:
                        return                   # nor did all of it: the request ran out of its time
                    self.received()
                    answer = aggregator.submit(body, self.client_address[0])
                except Refused as refusal:
                    answer = refusal.fields
                say('submission', source=self.client_address[0],
                    **{name: answer.get(name) for name in ('code', 'epoch', 'commitment', 'limit', 'field')})
                self.answer(answer)

            def log_message(self, *args):
                pass

        class Server(ThreadingHTTPServer):
            """At most MOST_CONNECTIONS at one time; one more is closed unanswered."""
            daemon_threads = True
            slots = threading.BoundedSemaphore(MOST_CONNECTIONS)

            def process_request(self, request, client_address):
                if not self.slots.acquire(blocking=False):
                    return self.shutdown_request(request)
                super().process_request(request, client_address)

            def process_request_thread(self, request, client_address):
                try:
                    super().process_request_thread(request, client_address)
                finally:
                    self.slots.release()

        server = Server((LISTEN_ON, self.args.port), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        return server

    def run(self):
        try:
            self.view = self.look()     # so that the first submission is answered from the chain as it stands
        except (ComparisonError, ChainViewError, RpcError, OSError, ValueError) as error:
            raise Refused('unavailable', f'the chain gave no answer: {error}'[:200])
        server = self.serve()
        say('listening', url=f'http://{LISTEN_ON}:{server.server_address[1]}', **{
            name: value for name, value in self.terms().items() if name not in ('code', 'sent', 'epoch')})
        try:
            while True:
                try:
                    self.turn()
                except (ComparisonError, ChainViewError, RpcError, OSError, ValueError) as error:
                    if self.once('chain', type(error).__name__):
                        say('waiting', code='unavailable', detail=f'the chain gave no answer: {error}'[:200],
                            sent=NOTHING_SENT)
                time.sleep(self.args.poll_seconds)
        finally:
            server.shutdown()
            server.server_close()


def started(view):
    """Which start of its epoch a view shows: the starting block, the starting time and the seed."""
    return view.get('start_block'), view.get('start'), view.get('seed')


def replaced(held, shown):
    """Whether `shown` is another start than `held`. A seed that was waiting and is now fixed is the same
    start; another starting block or time, or a fixed seed that changed or is waiting again, is not."""
    if held is None:
        return False
    return held[:2] != shown[:2] or (held[2] not in (None, bytes(32)) and held[2] != shown[2])


def path_in(commitments, position):
    """The path of the commitment at `position` in the tree `recordLeaves` computes: leaf i is
    hash(0x00 ‖ commitment i), the row is extended with 32 zero bytes up to the next power of two, and
    neighbours are paired left to right with hash(0x01 ‖ left ‖ right)."""
    row = [keccak(b'\x00' + commitment) for commitment in commitments]
    width = 1
    while width < len(row):
        width *= 2
    row += [bytes(32)] * (width - len(row))
    path = []
    while len(row) > 1:
        path.append(row[position ^ 1])
        row = [keccak(b'\x01' + left + right) for left, right in zip(row[::2], row[1::2])]
        position >>= 1
    return path


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--settings', required=True, help='the settings file of the chain')
    parser.add_argument('--mine', required=True, help='the address of the mine')
    parser.add_argument('--policy', required=True, help='the policy file; the program does not start without it')
    parser.add_argument('--sending-key-file', required=True,
                        help='a file holding the key of the address that pays for the transactions')
    parser.add_argument('--port', type=int, required=True, help='the loopback port to listen on')
    parser.add_argument('--poll-seconds', type=float, default=1.0, help='how often the chain is looked at')
    parser.add_argument('--receipt-seconds', type=float, default=60.0, help='how long a transaction is waited for')
    args = parser.parse_args(argv)
    try:
        Aggregator(args).run()
    except Refused as refusal:
        say('refused', **refusal.fields)
        return 2
    except KeyboardInterrupt:
        return 0
    return 0


if __name__ == '__main__':
    sys.exit(main())
