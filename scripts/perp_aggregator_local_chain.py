#!/usr/bin/env python3
"""Local-chain script: the reference aggregator and miners that commit through it, on a disposable Anvil.

Loopback only, on top of `scripts/perp_miner_local_chain.py`: the Anvil is started here on a free port and
stopped here, every key is made here from random bytes for one run, and every aggregator is a process started
here on a free loopback port and stopped here. The mine is the test contract `MineWithALeavesLimit`, the mine
over a chain layer that declares a largest list for `recordLeaves`: HyperEVM's own layer left that figure
unset when this was written, so its build refused every list. Ticket 67 has since set it, at 2,500; the test
contract, with its 4,096, is kept here.

    python -B scripts/perp_aggregator_local_chain.py    # two miners commit through one aggregator; a report

The modulus is the test modulus, whose factors are public. A passing run records implemented behaviour; it
authorizes no deployment, signing or use of capital.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import http.client
import json
import secrets
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from eth_abi import decode, encode
from eth_account import Account
from eth_utils import keccak, to_checksum_address
from scripts.perp_miner_local_chain import (FORGE, MODULUS, PYTHON, LocalChain, Miner, address_of, build_miner,
                                            free_port, selector, write_settings)

AGGREGATOR = ROOT / 'perp_services/aggregator.py'
MINER = ROOT / 'perp_miner/mine_through_aggregator.py'
LEAVES_RECORDED = '0x' + keccak(text='LeavesRecorded(uint256,bytes32,bytes32[])').hex()
ROOT_RECORDED = '0x' + keccak(text='RootRecorded(uint256,bytes32,bytes32)').hex()
COLLECTED = '0x' + keccak(text='Collected(uint256,address,uint256,uint256,address,address)').hex()
POLICY = dict(
    payee=None, named_payee_required=False, smallest_tip='0', starts_epochs=True,
    intake=dict(max_total_bytes=1_000_000, max_total_count=1_000, max_per_source=100),
    schedule=dict(posting_interval_seconds=4, intake_cutoff_seconds=8, fallback_cutoff_seconds=4))


def build_mine_with_a_leaves_limit():
    """Compile the PRRP workspace where it stands; return the creation code of the test mine whose chain layer
    declares 4,096 as the largest list of leaves, as hex digits."""
    workspace = ROOT / 'contracts/perp'
    subprocess.run([FORGE, 'build', '--root', str(workspace), '--offline'], check=True, stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL, cwd=ROOT)
    built = workspace / 'out/PrrpMineCommitments.t.sol/MineWithALeavesLimit.json'
    return json.loads(built.read_text())['bytecode']['object'][2:]


def deploy_mine(chain, creation_code, *, squarings, rounds, work_window, proof_window, budget, era_length=1_000):
    """Deploy the test mine with a leaves limit; return (mine, token). Epoch 1 may start at once."""
    arguments = encode(['bytes', 'uint256[7]'], [bytes.fromhex(MODULUS[2:]),
                                                  [squarings, work_window, proof_window, budget, era_length, rounds, 0]])
    receipt = chain.send({'data': '0x' + creation_code + arguments.hex(), 'gas': hex(12_000_000)})
    mine = to_checksum_address(receipt['contractAddress'])
    (token,) = chain.call(mine, 'token()', returns=['address'])
    return mine, to_checksum_address(token)


def ask(url, method, path, body=None, *, source=None, raw=None):
    """One HTTP call to an aggregator; returns the JSON answer. `source` is the loopback address the call is
    made from, which is what an aggregator counts as the source; `raw` sends those bytes instead of JSON."""
    host, port = url.removeprefix('http://').split(':')
    connection = http.client.HTTPConnection(host, int(port), timeout=10,
                                            source_address=(source, 0) if source else None)
    try:
        data = raw if raw is not None else None if body is None else json.dumps(body).encode()
        connection.request(method, path, body=data, headers={'Content-Type': 'application/json'} if data else {})
        return json.loads(connection.getresponse().read())
    finally:
        connection.close()


def submit(url, epoch, commitment, *, tip='0', payee='0x' + '00' * 20, source=None, **more):
    return ask(url, 'POST', '/commitments', dict(epoch=epoch, commitment=commitment, tip=tip, payee=payee, **more),
               source=source)


def worthless(label):
    """A commitment nobody can prove: the hash of a label."""
    return '0x' + keccak(text=label).hex()


def leaves_recorded(chain, mine):
    """Every `LeavesRecorded` of the mine in the history the node serves now: epoch, root, the list, and the
    transaction."""
    return [dict(epoch=int(log['topics'][1], 16), root=log['topics'][2],
                 commitments=['0x' + c.hex() for c in decode(['bytes32[]'], bytes.fromhex(log['data'][2:]))[0]],
                 transaction=log['transactionHash'], block_number=int(log['blockNumber'], 16))
            for log in chain.logs(mine, LEAVES_RECORDED)]


class Program:
    """A program started here whose steps are JSON lines: the steps, and all it printed."""

    def __init__(self, command, cwd):
        self.steps, self.text = [], ''
        self.process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, cwd=cwd)
        self._arrived = threading.Condition()
        self._reader = threading.Thread(target=self._read, daemon=True)
        self._reader.start()

    def _read(self):
        for line in self.process.stdout:
            with self._arrived:
                self.text += line
                try:
                    self.steps.append(json.loads(line))
                except ValueError:
                    self.steps.append(dict(step='not_json', text=line))
                self._arrived.notify_all()

    def wait_for(self, wanted, timeout=60):
        end, examined = time.time() + timeout, 0
        with self._arrived:
            while True:
                for step in self.steps[examined:]:
                    if wanted(step):
                        return step
                examined = len(self.steps)
                if self.process.poll() is not None and not self._reader.is_alive() and examined == len(self.steps):
                    raise AssertionError(f'the program ended without the awaited step:\n{self.text}')
                if time.time() > end:
                    raise AssertionError(f'the awaited step did not come in {timeout} seconds:\n{self.text}')
                self._arrived.wait(.2)

    def named(self, name):
        return [step for step in self.steps if step.get('step') == name]

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self._reader.join()
        self.process.stdout.close()


class Aggregator(Program):
    """One run of the reference aggregator: its own sending address, made here, and its address on loopback.
    `policy` replaces entries of `POLICY`; `wei` funds the sending address."""

    def __init__(self, chain, directory, *, settings, mine, name='aggregator', wei=10 ** 18, **policy):
        directory = Path(directory) / name
        directory.mkdir()
        key = secrets.token_bytes(32)
        self.sender = Account.from_key(key).address
        chain.fund(self.sender, wei)
        key_file = directory / 'sending-key'
        key_file.write_text('0x' + key.hex())
        key_file.chmod(0o600)
        self.payee = policy.pop('payee', None) or address_of(f'{name}: the payee of an aggregator')
        self.policy = {**POLICY, **policy, 'payee': self.payee}
        policy_file = directory / 'policy.json'
        policy_file.write_text(json.dumps(self.policy, indent=2))
        port = free_port()
        self.url = f'http://127.0.0.1:{port}'
        super().__init__([PYTHON, '-B', str(AGGREGATOR), '--settings', str(settings), '--mine', mine,
                          '--policy', str(policy_file), '--sending-key-file', str(key_file), '--port', str(port),
                          '--poll-seconds', '0.2'], directory)
        try:
            self.wait_for(lambda step: step['step'] == 'listening')
            if int(self.terms()['sender'], 16) != int(self.sender, 16):
                raise RuntimeError('The aggregator started here is not the one answering')
        except BaseException:
            self.close()
            raise

    def terms(self):
        return ask(self.url, 'GET', '/terms')


class BareRootAggregator:
    """A stand-in for an aggregator that keeps its leaves to itself: every commitment handed to it is put under
    a root of two leaves, the other a filler, which it records at once with the bare `recordRoot` from the
    node's own account. The path exists nowhere but here. Not the reference aggregator: it bounds nothing."""

    def __init__(self, chain, mine):
        self.paths, held = {}, self

        class Handler(BaseHTTPRequestHandler):
            def answer(self, body):
                reply = json.dumps(body).encode()
                self.send_response(200)
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(reply)))
                self.end_headers()
                self.wfile.write(reply)

            def do_GET(self):
                if self.path == '/terms':
                    return self.answer(dict(service='aggregator', chain_id=31337, mine=mine, payee='0x' + '00' * 20,
                                            smallest_tip='0', named_payee_required=False,
                                            records_with='recordRoot'))
                known = held.paths.get(self.path.rsplit('/', 1)[-1])
                self.answer(dict(code='executed', sent='sent_known', **known) if known
                            else dict(code='unavailable', sent='nothing_sent'))

            def do_POST(self):
                request = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
                leaf = keccak(b'\x00' + bytes.fromhex(request['commitment'][2:]))
                filler = keccak(b'\x00' + keccak(text='a filler'))
                root = keccak(b'\x01' + filler + leaf)
                receipt = chain.send({'to': mine, 'gas': hex(1_000_000),
                                      'data': selector('recordRoot(uint256,bytes32)')
                                      + encode(['uint256', 'bytes32'], [request['epoch'], root]).hex()})
                held.paths[request['commitment']] = dict(
                    epoch=request['epoch'], commitment=request['commitment'], root='0x' + root.hex(), position=1,
                    path=['0x' + filler.hex()], transaction=receipt['transactionHash'])
                self.answer(dict(code='accepted', sent='nothing_sent', epoch=request['epoch'],
                                 commitment=request['commitment']))

            def log_message(self, *args):
                pass

        self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.url = f'http://127.0.0.1:{self.server.server_address[1]}'
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()


class Front:
    """A forwarding address in front of an aggregator that keeps what came through: (method, path, body)."""

    def __init__(self, upstream):
        self.requests, front = [], self

        class Handler(BaseHTTPRequestHandler):
            def forward(self, body=None):
                front.requests.append((self.command, self.path, body and body.decode()))
                reply = json.dumps(ask(upstream, self.command, self.path, raw=body)).encode()
                self.send_response(200)
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(reply)))
                self.end_headers()
                self.wfile.write(reply)

            def do_GET(self):
                self.forward()

            def do_POST(self):
                self.forward(self.rfile.read(int(self.headers['Content-Length'])))

            def log_message(self, *args):
                pass

        self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.url = f'http://127.0.0.1:{self.server.server_address[1]}'
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()


def through(aggregators, *, tip=0, payee=None, fallback_cutoff_seconds=4):
    """The options of a miner that commits through `aggregators`, in the order given."""
    options = [option for url in aggregators for option in ('--aggregator', url)]
    options += ['--tip', str(tip), '--fallback-cutoff-seconds', str(fallback_cutoff_seconds),
                '--receipt-seconds', '60']
    return options + (['--payee', payee] if payee else [])


def main():
    with tempfile.TemporaryDirectory(prefix='perp-aggregator-local-') as directory, LocalChain() as chain:
        creation_code, computer = build_mine_with_a_leaves_limit(), build_miner(Path(directory) / 'build')
        mine, token = deploy_mine(chain, creation_code, squarings=2 ** 20, rounds=64, work_window=30,
                                  proof_window=20, budget=10 ** 21 + 1)
        settings = write_settings(directory, [(chain.url, True)])
        aggregator = Aggregator(chain, directory, settings=settings, mine=mine)
        miners = []
        try:
            for name, tip, payee in (('named', 7 * 10 ** 18, None),
                                     ('other', 3 * 10 ** 18, address_of('another payee'))):
                recipient = Account.from_key(secrets.token_bytes(32))
                recipient_key_file = Path(directory) / f'{name}-recipient-key'
                recipient_key_file.write_text('0x' + recipient.key.hex())
                recipient_key_file.chmod(0o600)
                miners.append(Miner(chain, directory, settings=settings, mine=mine, computer=computer, name=name,
                                    recipient=recipient.address,
                                    program=MINER, options=[*through([aggregator.url], tip=tip, payee=payee),
                                                            '--recipient-key-file', str(recipient_key_file)]))
            statuses = [miner.finish() for miner in miners]
        finally:
            for miner in miners:
                miner.close()
            aggregator.close()
        print(json.dumps(dict(
            exit_statuses=statuses, mine=mine, token=token, aggregator=dict(
                sender=aggregator.sender, payee=aggregator.payee, steps=aggregator.steps,
                payee_balance=str(chain.balance_of(token, aggregator.payee))),
            leaves_recorded=leaves_recorded(chain, mine),
            miners=[dict(sender=miner.sender, steps=miner.steps) for miner in miners]), indent=2))
    return max(statuses)


if __name__ == '__main__':
    sys.exit(main())
