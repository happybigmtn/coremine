#!/usr/bin/env python3
"""Local-chain script: the reference miner left running over several consecutive short epochs.

Loopback only, and built on `scripts/perp_miner_local_chain.py`: every chain is a disposable Anvil started
here on a free port and stopped here, the mine is deployed from Anvil's unlocked test account, a miner's
sending key is made from random bytes for one run, and no key of a recipient exists. On top of that this
script can

- start every epoch itself, a stated number of seconds after the previous commitment deadline, and fix its
  seed in the next block (`Starter`), so that the lateness `d` of an epoch is the script's choice;
- pace the miner (`PacedComputer`): the computing program is run behind `scripts/perp_miner_pace.py`, which
  holds its result back until a stated number of seconds have passed, so that a computation takes a stated
  share of a short work window whatever the machine;
- stand in for the chain's fee market (`PricedEndpoint`): an endpoint that takes a transaction below its
  floor price and keeps it, as a node keeps one it cannot include yet, and passes it on when a replacement
  or a lower floor allows;
- halt the chain, and make the token refuse every creation for a while.

    python -B scripts/perp_miner_keeps_mining.py        # the three timing runs; about six minutes

prints, for each of the three runs of the acceptance criteria, `c`, `m`, `P`, `d`, whether
`c + m <= P - d` held, and the miner's transactions in each steady epoch. The windows are the real
configuration scaled to short epochs: the work window equals the proof window and the margin is a quarter
of it.

The modulus is the test modulus, whose factors are public. A passing run records implemented behaviour;
it authorizes no deployment, signing or use of capital.
"""
import json
import shutil
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import rlp
from eth_abi import decode
from eth_account import Account
from eth_utils import keccak, to_checksum_address
from perp_services.chain_view import RpcError, http_rpc
from scripts.perp_miner_local_chain import (
    CLAIM_VERIFIED, EPOCH_STARTED, PROOF_TYPE, PYTHON, SEED_FIXED, LocalChain, Miner, ScriptedEndpoint,
    address_of, build_contracts, build_miner, selector, write_settings)

PROGRAM = ROOT / 'perp_miner/keep_mining.py'
PACE = ROOT / 'scripts/perp_miner_pace.py'
ROUNDS = 64
SQUARINGS = 2 ** 18                 # a fraction of a second of computing: the pace is set by the script
BUDGET = 10 ** 21 + 1
WINDOW = 40                         # the work window and the proof window of the timing runs, in seconds
MARGIN = WINDOW // 4                # the proof margin: a quarter of the window, as 900 seconds are of 3,600
# The contracts are built for Cancun (contracts/perp/foundry.toml), and the gas figures of the mine's chain layer
# were measured at Cancun's prices. A node left at a newer default prices the built-in modular exponentiation
# higher, and a proof then needs more than the most gas the mine gives one item of a `mine` call.
HARDFORK = 'cancun'
LATEST_TYPES = ['uint256', 'bytes32', 'uint256', 'uint256', 'uint256', 'uint8', 'uint8']
VOID, START_DUE = 5, 2
MINE_TYPES = ['(uint256,bytes32)', PROOF_TYPE, '(uint256,address)[]']
MINE = selector(f'mine((uint256,bytes32),{PROOF_TYPE},(uint256,address)[])')
RECORD_COMMITMENT = selector('recordCommitment(uint256,bytes32)')
ADVANCE = selector('advance()')
EVENTS = {
    EPOCH_STARTED: 'started',
    SEED_FIXED: 'seeded',
    CLAIM_VERIFIED: 'verified',
    '0x' + keccak(text='Collected(uint256,address,uint256,uint256,address,address)').hex(): 'collected',
    '0x' + keccak(text='CommitmentRecorded(uint256,bytes32,bytes32)').hex(): 'committed',
    '0x' + keccak(text='ProofSkipped(uint256,address,uint256,bytes4)').hex(): 'proof_skipped',
    '0x' + keccak(text='CollectionSkipped(uint256,address,uint256,bytes4)').hex(): 'collection_skipped',
    '0x' + keccak(text='CommitmentSkipped(uint256,bytes32,bytes4)').hex(): 'commitment_skipped',
}
# A stand-in for the token that answers `balanceOf` with zero and refuses every other call: while it is in
# place, every creation of PRRP fails. Its storage is not touched, so putting the token's code back restores it.
REFUSING_TOKEN = '0x60003560e01c6370a082311460145760006000fd5b600060005260206000f3'


class PacedComputer:
    """The computing program behind the pacing program: `path` is what the miner is given as its computer."""

    def __init__(self, directory, computer, seconds):
        self.file = Path(directory) / 'pace.json'
        self.path = Path(directory) / 'paced-perp-miner'
        self.pace = dict(seconds=seconds, epochs={})
        self.file.write_text(json.dumps(self.pace))
        # Only `run` is paced; the rules and `prove` go straight to the real program.
        self.path.write_text(f'#!/bin/sh\n[ "$1" = run ] || exec "{computer}" "$@"\n'
                             f'exec "{PYTHON}" -B "{PACE}" "{computer}" "{self.file}" "$@"\n')
        self.path.chmod(0o755)

    def set(self, epoch, seconds):
        """From now on the computation of `epoch` takes `seconds`."""
        self.pace['epochs'][str(epoch)] = seconds
        replacement = self.file.with_suffix('.new')
        replacement.write_text(json.dumps(self.pace))
        replacement.replace(self.file)

    def finished(self):
        """What the real program has finished computing: (epoch, clock, its `result` step), in order."""
        log = Path(str(self.file) + '.log')
        if not log.exists():
            return []
        return [(entry['epoch'], entry['printed_at'], json.loads(entry['line']))
                for entry in map(json.loads, log.read_text().splitlines())]


class Starter:
    """Another party with gas: it starts every epoch `late` seconds after the previous commitment deadline,
    in the block that carries exactly that timestamp, and fixes the seed in the next block.

    `after_start(number)`, when given, is called between the two: what it does happens while the new epoch
    has no seed.
    """

    def __init__(self, chain, mine, late=0, after_start=None):
        self.chain, self.mine, self.late, self.after_start = chain, mine, late, after_start
        self.problem = None
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, daemon=True)
        self._thread.start()

    def _run(self):
        try:
            while not self._stop.is_set():
                number, _, _, commit_deadline, _, state, _ = self.chain.call(self.mine, 'latest()',
                                                                             returns=LATEST_TYPES)
                due = 0 if number == 0 or state == VOID else commit_deadline + self.late
                # A transaction sent now is included in the next block, which is dated one second later.
                if int(self.chain.block()['timestamp'], 16) >= due - 1:
                    self.chain.advance(self.mine)
                    if self.chain.latest_epoch(self.mine) == number + 1:
                        if self.after_start is not None:
                            self.after_start(number + 1)
                        self.chain.advance(self.mine)
                self._stop.wait(.05)
        except Exception as problem:        # reported by the scene, which fails with it
            if not self._stop.is_set():
                self.problem = problem

    def close(self):
        self._stop.set()
        self._thread.join()


class PricedEndpoint(ScriptedEndpoint):
    """An endpoint in front of the local chain that stands in for the chain's fee market.

    A transaction whose gas price is below `floor` is taken and kept, as a node keeps a transaction it
    cannot include yet; it reaches the chain when a replacement at the same nonce bids at least the floor or
    the floor comes down, and a sender's transactions reach the chain in the order of their nonces. A
    replacement must bid a tenth more than what it replaces. `eth_gasPrice` reports no less than the floor.
    Every transaction that arrives is listed in `bids`; `on_bid(bid)`, when set, is called before the bid is
    judged, and may change the floor.
    """

    def __init__(self, upstream):
        self.floor, self.bids, self.on_bid = 0, [], None
        self._kept = {}             # sender -> {nonce: bid}
        self._lock = threading.RLock()
        self._chain = http_rpc(upstream)
        super().__init__(upstream)

    def answer(self, method, params, forward):
        if method == 'eth_sendRawTransaction':
            raw = bytes.fromhex(params[0][2:])
            fields = rlp.decode(raw)
            bid = dict(at=time.time(), sender=Account.recover_transaction(params[0]),
                       nonce=int.from_bytes(fields[0], 'big'), gas_price=int.from_bytes(fields[1], 'big'),
                       gas=int.from_bytes(fields[2], 'big'), input='0x' + fields[5].hex(),
                       hash='0x' + keccak(raw).hex(), raw=params[0])
            with self._lock:
                self.bids.append(bid)
                if self.on_bid is not None:
                    self.on_bid(bid)
                kept = self._kept.setdefault(bid['sender'], {})
                replaced = kept.get(bid['nonce'])
                if replaced is not None and bid['gas_price'] * 10 < replaced['gas_price'] * 11:
                    raise RpcError(dict(code=-32000, message='replacement transaction underpriced'))
                kept[bid['nonce']] = bid
                self._pass_on(bid['sender'])
            return bid['hash']
        if method == 'eth_getTransactionCount' and params[1] == 'pending':
            with self._lock:
                kept = self._kept.get(to_checksum_address(params[0]), {})
                return hex(max([int(forward(method, params), 16)] + [nonce + 1 for nonce in kept]))
        if method == 'eth_gasPrice':
            return hex(max(int(forward(method, params), 16), self.floor))
        return super().answer(method, params, forward)

    def _pass_on(self, sender):
        kept = self._kept[sender]
        for nonce in sorted(kept):
            if kept[nonce]['gas_price'] < self.floor:
                break
            try:
                self._chain('eth_sendRawTransaction', [kept[nonce]['raw']])
            except RpcError:
                pass                # the chain has that nonce already: an earlier bid was included
            del kept[nonce]

    def set_floor(self, price):
        with self._lock:
            self.floor = price
            for sender in self._kept:
                self._pass_on(sender)


class Scene:
    """One local chain with a mine on it and one miner left running against it; `close` stops all of it."""

    def __init__(self, label, creation_code, computer, *, work_window, proof_window, margin, wait, epochs,
                 late=None, pace=None, options=(), block_gas_limit=None, priced=False, squarings=SQUARINGS):
        self.label, self.work_window, self.proof_window, self.margin = label, work_window, proof_window, margin
        self.late, self.pace, self.epochs, self._closing = late, pace, epochs, []
        self.dir = tempfile.mkdtemp(prefix='perp-miner-keeps-')
        self._closing.append(lambda: shutil.rmtree(self.dir, ignore_errors=True))
        self.chain = LocalChain(hardfork=HARDFORK)
        self._closing.append(self.chain.close)
        try:
            self.mine, self.token = self.chain.deploy_mine(
                creation_code, squarings=squarings, rounds=ROUNDS, work_window=work_window,
                proof_window=proof_window, budget=BUDGET)
            self.recipient = address_of(f'{label}: a recipient nobody holds a key for')
            self.endpoint = (PricedEndpoint if priced else ScriptedEndpoint)(self.chain.url)
            self._closing.append(self.endpoint.close)
            self.paced = None if pace is None else PacedComputer(self.dir, computer, pace)
            self.settings = write_settings(self.dir, [(self.endpoint.url, True)], wait=wait, proof_margin=margin,
                                           block_gas_limit=block_gas_limit)
            self.options = ['--epochs', str(epochs), *options]
            self.computer = computer if self.paced is None else self.paced.path
            self.starter = self.miner = None
        except BaseException:
            self.close()
            raise

    def close(self):
        while self._closing:
            self._closing.pop()()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def start(self, after_start=None):
        """Start the party that starts the epochs, when the scene has one, and the miner."""
        if self.late is not None:
            self.starter = Starter(self.chain, self.mine, self.late, after_start)
            self._closing.append(self.starter.close)
        self.miner = Miner(self.chain, self.dir, settings=self.settings, mine=self.mine,
                           recipient=self.recipient, computer=self.computer, program=PROGRAM,
                           options=self.options, wei=1_000 * 10 ** 18)
        self._closing.append(self.miner.close)
        return self.miner

    def state_of(self, number):
        return self.chain.call(self.mine, 'stateOf(uint256)', ['uint256'], [number], ['uint8'])[0]

    def wait_until(self, condition, timeout=600):
        """Wait until `condition()` holds; an error if the miner ends or time runs out first."""
        end = time.time() + timeout
        while not condition():
            if self.miner.process.poll() is not None or time.time() > end:
                raise AssertionError(f'{self.label}: the awaited moment did not come:\n{self.miner.text}')
            time.sleep(.05)

    def finish(self, timeout=900):
        """Wait for the miner to end, stop the starter, and return the record of the run."""
        status = self.miner.finish(timeout)
        if self.starter is not None:
            self.starter.close()
            if self.starter.problem is not None:
                raise self.starter.problem
        return self.record(status)

    def record(self, status):
        """What the chain and the miner's output show of the run, read here and not taken from the miner."""
        chain, mine, miner = self.chain, self.mine, self.miner
        epochs = {}
        for number in range(1, chain.latest_epoch(mine) + 1):
            epoch = chain.epoch(mine, number)
            epochs[number] = dict(start=epoch['start'], commit_deadline=epoch['commit_deadline'],
                                  proof_deadline=epoch['proof_deadline'], count=epoch['count'],
                                  budget=epoch['budget'], state=self.state_of(number),
                                  claim=chain.claim(mine, number, self.recipient)[0])
        return dict(label=self.label, exit_status=status, work_window=self.work_window,
                    proof_window=self.proof_window, margin=self.margin, late=self.late, pace=self.pace,
                    mine=mine, token=self.token, recipient=self.recipient, sender=miner.sender, epochs=epochs,
                    transactions=[self.described(sent) for sent in chain.transactions_from(miner.sender)],
                    steps=[dict(step, at=at) for step, at in zip(miner.steps, miner.at)], text=miner.text,
                    balance=chain.balance_of(self.token, self.recipient),
                    raw_transactions=self.endpoint.raw_transactions(),
                    bids=[{name: value for name, value in bid.items() if name != 'raw'}
                          for bid in getattr(self.endpoint, 'bids', ())],
                    computed=self.paced.finished() if self.paced is not None else [])

    def described(self, sent):
        """One transaction of the miner as the chain holds it: what it called, what it carried, what happened."""
        receipt = self.chain.rpc('eth_getTransactionReceipt', [sent['hash']])
        described = dict(hash=sent['hash'], nonce=int(sent['nonce'], 16), gas=int(sent['gas'], 16),
                         gas_price=int(sent['gasPrice'], 16), block=int(sent['blockNumber'], 16),
                         timestamp=int(self.chain.block(int(sent['blockNumber'], 16))['timestamp'], 16),
                         executed=receipt['status'] == '0x1', commitment_epoch=None, proof_epoch=None,
                         collections=[], **{name: [] for name in EVENTS.values()})
        call = sent['input'][:10]
        if call == MINE:
            commitment, proof, collections = decode(MINE_TYPES, bytes.fromhex(sent['input'][10:]))
            described.update(call='mine', commitment_epoch=commitment[0] or None, proof_epoch=proof[0] or None,
                             commitment='0x' + commitment[1].hex(), collections=[item[0] for item in collections],
                             result=proof[2].hex(), proof_value=proof[3].hex())
        elif call == RECORD_COMMITMENT:
            number, commitment = decode(['uint256', 'bytes32'], bytes.fromhex(sent['input'][10:]))
            described.update(call='record_commitment', commitment_epoch=number, commitment='0x' + commitment.hex())
        else:
            described.update(call='advance' if call == ADVANCE else call)
        for log in receipt['logs']:
            if int(log['address'], 16) == int(self.mine, 16) and log['topics'][0] in EVENTS:
                described[EVENTS[log['topics'][0]]].append(int(log['topics'][1], 16))
        return described


def in_epoch(record, number):
    """The miner's transactions included from the start of epoch `number` to the start of the next."""
    epochs = record['epochs']
    end = epochs[number + 1]['start'] if number + 1 in epochs else float('inf')
    return [sent for sent in record['transactions'] if epochs[number]['start'] <= sent['timestamp'] < end]


def timing(record, number):
    """The quantities of the condition for a shared call in epoch `number`, as the script observed them.

    `P` and `d` are read from the chain; `m` is the margin the script wrote into the settings file; `c` is
    this machine's clock when the miner printed the computing program's `result` for the epoch, less the
    epoch's start. The miner's own statement of the same, from its `timing` step, is given beside them.
    """
    epochs = record['epochs']
    before, epoch = epochs[number - 1], epochs[number]
    steps = record['steps']
    seeded = max(index for index, step in enumerate(steps) if step['step'] == 'seed' and step['epoch'] == number)
    ready = next(step['at'] for step in steps[seeded:] if step['step'] == 'result')
    said = next((step for step in record['steps']
                 if step['step'] == 'timing' and step['proof_epoch'] == number - 1), None)
    c, m = round(ready - epoch['start'], 1), record['margin']
    P, d = before['proof_deadline'] - before['commit_deadline'], epoch['start'] - before['commit_deadline']
    return dict(epoch=number, c=c, m=m, P=P, d=d, held=c + m <= P - d,
                miner=said and dict(c=said['c'], m=said['m'], P=said['P'], d=said['d'],
                                    shares_a_call=said['shares_a_call'], sent=said['sent'], reason=said['reason']),
                transactions=[dict(call=sent['call'], commitment_epoch=sent['commitment_epoch'],
                                   proof_epoch=sent['proof_epoch'], collections=sent['collections'],
                                   seconds_after_start=sent['timestamp'] - epoch['start'])
                              for sent in in_epoch(record, number)])


def timing_run(label, creation_code, computer, *, share, late, epochs=7):
    """A miner paced to need `share` of the window, every epoch started `late` seconds after the previous
    commitment deadline by the script; the miner's own wait is a whole window, so it starts none."""
    with Scene(label, creation_code, computer, work_window=WINDOW, proof_window=WINDOW, margin=MARGIN,
               wait=(WINDOW, WINDOW), epochs=epochs, late=late, pace=share * WINDOW) as scene:
        scene.start()
        return scene.finish()


TIMING_RUNS = dict(
    reference=dict(share=.8, late=0),            # the reference speed: two transactions an epoch
    faster=dict(share=.6, late=0),               # one combined transaction an epoch
    faster_started_late=dict(share=.6, late=WINDOW // 5),   # two again
)
STEADY = range(3, 8)                             # five consecutive epochs after the first two


def together(runs):
    """Run every `name: function` at once, each on a chain of its own; return `name: its result or its error`."""
    results = {}

    def run(name, function):
        try:
            results[name] = function()
        except BaseException as error:
            results[name] = error

    threads = [threading.Thread(target=run, args=item) for item in runs.items()]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='perp-miner-keeps-build-') as build:
        creation_code, computer = build_contracts(), build_miner(build)
        records = together({name: (lambda name=name, run=run: timing_run(name, creation_code, computer, **run))
                            for name, run in TIMING_RUNS.items()})
    status = 0
    for name, record in records.items():
        if isinstance(record, BaseException):
            print(json.dumps(dict(run=name, failed=repr(record))))
            status = 1
            continue
        rows = [timing(record, number) for number in STEADY]
        print(json.dumps(dict(
            run=name, share_of_the_window_the_miner_needs=TIMING_RUNS[name]['share'],
            started_late_by_seconds=TIMING_RUNS[name]['late'], exit_status=record['exit_status'],
            condition='c + m <= P - d', epochs=rows,
            transactions_in_each_steady_epoch=sorted({len(row['transactions']) for row in rows}),
            verified_epochs=sorted(n for n, epoch in record['epochs'].items() if epoch['claim']),
            collected_epochs=sorted(n for n, epoch in record['epochs'].items() if epoch['claim'] == 2),
            recipient_balance=str(record['balance'])), indent=2))
        status = status or record['exit_status']
    return status


if __name__ == '__main__':
    sys.exit(main())
