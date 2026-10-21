#!/usr/bin/env python3
"""Local-chain script: a disposable Anvil with a mine on it, scripted endpoints, and the miner run against them.

Loopback only. The Anvil is started here on a free port, produces a block every second, and is
stopped here. The mine is deployed from Anvil's built-in unlocked test account through
eth_sendTransaction, so that account's key is never read. A miner's sending key is made here from
random bytes, funded by `anvil_setBalance` and written to a file in a temporary directory: it has
never existed anywhere else and is worth nothing. The recipient is an address made from a label;
no key of it exists. Nothing in this file takes an endpoint address from outside: it only talks to
the process it started and to the forwarding endpoints it runs in front of that process.

    python -B scripts/perp_miner_local_chain.py        # one miner mines one epoch; prints a report

The modulus is the test modulus, whose factors are public. A passing run records implemented
behaviour; it authorizes no deployment, signing or use of capital.
"""
import copy
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from eth_abi import decode, encode
from eth_utils import keccak, to_checksum_address
from perp_services.chain_view import http_rpc



def foundry_tool(name, environ=os.environ):
    """Foundry's `name` (anvil, forge): the path in $ANVIL or $FORGE, else the one on PATH, else where foundryup
    installs it."""
    named = environ.get(name.upper())
    if named:
        return named
    found = shutil.which(name, path=environ.get('PATH', ''))
    if found:
        return found
    return str(Path(environ.get('HOME') or Path.home()) / '.foundry' / 'bin' / name)


ANVIL = foundry_tool('anvil')
FORGE = foundry_tool('forge')
PYTHON = sys.executable
PROGRAM = ROOT / 'perp_miner/mine_epoch.py'
LOCAL_CHAIN_ID = 31337
LOCAL_SETTINGS = ROOT / 'perp_services/chains/local.json'
MODULUS = json.loads((ROOT / 'contracts/perp/test/fixtures/test_modulus.json').read_text())['n']
ZERO_ADDRESS = '0x' + '00' * 20
ZERO_WORD = '0x' + '00' * 32
SHORT = ['--spacing', '64', '--digit-bits', '8']   # what the miner's README advises for short computations
EPOCH_FIELDS = ('start_block', 'start', 'commit_deadline', 'proof_deadline', 'prev_seed', 'prev_digest', 'seed',
                'digest', 'budget', 'count')
EPOCH_TYPES = ['uint64', 'uint64', 'uint256', 'uint256', 'bytes32', 'bytes32', 'bytes32', 'bytes32', 'uint256',
               'uint256']
PROOF_TYPE = '(uint256,address,bytes,bytes,uint16,uint256,address,bool,bytes32,uint256,bytes32[],bytes)'
EPOCH_STARTED = '0x' + keccak(text='EpochStarted(uint256,uint256,uint256,uint256,uint256)').hex()
SEED_FIXED = '0x' + keccak(text='SeedFixed(uint256,bytes32)').hex()
CLAIM_VERIFIED = '0x' + keccak(text='ClaimVerified(uint256,address,uint256,address,address)').hex()


def selector(signature):
    return '0x' + keccak(text=signature)[:4].hex()


def free_port():
    with socket.socket() as probe:
        probe.bind(('127.0.0.1', 0))
        return probe.getsockname()[1]


def address_of(label):
    """An address that is the hash of a label: nobody holds a key for it."""
    return to_checksum_address(keccak(text=label)[-20:])


def build_contracts():
    """Compile the PRRP workspace where it stands (its `out` and `cache`, which the checkout ignores, are on a
    disk and are what `forge test` uses too); return the creation code of the mine as hex digits."""
    workspace = ROOT / 'contracts/perp'
    subprocess.run([FORGE, 'build', '--root', str(workspace), '--offline'], check=True, stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL, cwd=ROOT)
    return json.loads((workspace / 'out/PrrpMine.sol/PrrpMine.json').read_text())['bytecode']['object'][2:]


def build_miner(directory):
    """Build the reference miner's computing program into `directory`; return its path."""
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={directory}'], check=True)
    return Path(directory) / 'perp-miner'


class LocalTransactionError(RuntimeError):
    """Original local refusal/timeout semantics, retaining the actual returned evidence."""
    def __init__(self, message, transaction_hash, receipt=None):
        super().__init__(message)
        self.transaction_hash = transaction_hash
        self.receipt = receipt


class LocalChain:
    """One disposable Anvil that produces a block every second, by this machine's clock or `seconds_ahead` of it.
    `hardfork` names the rules it prices by; without it the node uses its own default, the newest it knows."""

    def __init__(self, *, seconds_ahead=0, anvil=ANVIL, hardfork=None, chain_id=LOCAL_CHAIN_ID,
                 transaction_observer=None):
        self.transaction_observer = transaction_observer
        port = free_port()
        self.url = f'http://127.0.0.1:{port}'
        self.rpc = http_rpc(self.url)
        try:
            self.rpc('eth_chainId', [])
        except OSError:
            pass
        else:
            raise RuntimeError('Refusing to replace an existing RPC service')
        # A balance of the test accounts nobody else has shows that the process answering is the one started here.
        balance = 1_000 + secrets.randbelow(1_000_000)
        command = [anvil, '--port', str(port), '--chain-id', str(chain_id), '--block-time', '1',
                   '--balance', str(balance), '--silent']
        if seconds_ahead:
            command += ['--timestamp', str(int(time.time()) + seconds_ahead)]
        if hardfork:
            command += ['--hardfork', hardfork]
        self.process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            for _ in range(200):
                if self.process.poll() is not None:
                    raise RuntimeError('Local Anvil exited')
                try:
                    self.rpc('eth_chainId', [])
                    break
                except OSError:
                    time.sleep(.05)
            self.accounts = self.rpc('eth_accounts', [])
            if (self.process.poll() is not None or int(self.rpc('eth_chainId', []), 16) != chain_id
                    or int(self.rpc('eth_getBalance', [self.accounts[0], 'latest']), 16) != balance * 10 ** 18):
                raise RuntimeError('The process started here is not the one answering')
        except BaseException:
            self.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()

    # ------------------------------------------------------------------ reads

    def block(self, tag='latest'):
        return self.rpc('eth_getBlockByNumber', [tag if type(tag) is str else hex(tag), False])

    def height(self):
        return int(self.rpc('eth_blockNumber', []), 16)

    def call(self, to, signature, types=(), values=(), returns=()):
        data = selector(signature) + encode(list(types), list(values)).hex()
        return decode(list(returns), bytes.fromhex(self.rpc('eth_call', [{'to': to, 'data': data}, 'latest'])[2:]))

    def logs(self, address, topic):
        return self.rpc('eth_getLogs', [{'address': address, 'topics': [topic], 'fromBlock': '0x0',
                                         'toBlock': 'latest'}])

    def transaction(self, transaction_hash):
        return self.rpc('eth_getTransactionByHash', [transaction_hash])

    def transactions_from(self, sender):
        """Every transaction of `sender` in the history the node serves now, lowest block first."""
        found = []
        for number in range(self.height() + 1):
            for sent in self.rpc('eth_getBlockByNumber', [hex(number), True])['transactions']:
                if int(sent['from'], 16) == int(sender, 16):
                    found.append(sent)
        return found

    # ------------------------------------------------------------------ writes, from the node's own account

    def send(self, transaction):
        """Send from the first unlocked test account and wait for the receipt."""
        observer = getattr(self, 'transaction_observer', None)
        if observer is not None:
            observer(self, 'intent', {'request': dict(transaction, **{'from': self.accounts[0]})})
        sent = self.rpc('eth_sendTransaction', [dict(transaction, **{'from': self.accounts[0]})])
        if observer is not None:
            try:
                observer(self, 'submitted', {'transaction_hash': sent})
            except Exception as problem:
                problem.transaction_hash = sent
                raise
        for _ in range(400):
            receipt = self.rpc('eth_getTransactionReceipt', [sent])
            if receipt is not None:
                failure = LocalTransactionError(f'Local transaction was refused: {transaction}', sent, receipt)
                if observer is not None:
                    try:
                        observer(self, 'mined', {'transaction_hash': sent, 'receipt': receipt})
                    except Exception as problem:
                        problem.transaction_hash, problem.receipt = sent, receipt
                        if receipt['status'] == '0x1':
                            raise
                        failure.observation_error = problem
                        failure.add_note(f'Local transaction observation also failed: {problem}')
                if receipt['status'] != '0x1':
                    raise failure
                return receipt
            time.sleep(.02)
        raise LocalTransactionError('Local transaction was not included', sent)

    def fund(self, address, wei=10 ** 18):
        self.rpc('anvil_setBalance', [address, hex(wei)])

    def place_code(self, address, code):
        """Put `code` at `address`: a stand-in contract that no deployment made."""
        self.rpc('anvil_setCode', [address, code])

    def deploy_mine(self, creation_code, *, squarings, rounds, work_window, proof_window, budget, era_length=1_000):
        """Deploy the mine, whose constructor creates the token; return (mine, token). Epoch 1 may start at once."""
        arguments = encode(['bytes', 'uint256', 'uint256', 'uint256', 'uint256', 'uint256', 'uint256', 'uint256',
                            'bytes32'],
                           [bytes.fromhex(MODULUS[2:]), squarings, work_window, proof_window, budget, era_length,
                            rounds, 0, bytes(32)])
        receipt = self.send({'data': '0x' + creation_code + arguments.hex(), 'gas': hex(12_000_000)})
        mine = to_checksum_address(receipt['contractAddress'])
        (token,) = self.call(mine, 'token()', returns=['address'])
        return mine, to_checksum_address(token)

    def advance(self, mine):
        """`advance()` from the node's own account: another party starting an epoch or fixing its seed."""
        return self.send({'to': mine, 'data': selector('advance()'), 'gas': hex(1_000_000)})

    def epoch(self, mine, number):
        return dict(zip(EPOCH_FIELDS, self.call(mine, 'epoch(uint256)', ['uint256'], [number], EPOCH_TYPES)))

    def latest_epoch(self, mine):
        return self.call(mine, 'latestEpoch()', returns=['uint256'])[0]

    def balance_of(self, token, holder):
        return self.call(token, 'balanceOf(address)', ['address'], [holder], ['uint256'])[0]

    def claim(self, mine, number, recipient):
        """(state, tip, paid to): state 0 none, 1 verified, 2 collected."""
        return self.call(mine, 'claim(uint256,address)', ['uint256', 'address'], [number, recipient],
                         ['uint8', 'uint256', 'address'])

    def replace_blocks_from(self, number):
        """Replace block `number` and every later one with empty blocks; their transactions are dropped."""
        self.rpc('anvil_reorg', [self.height() - number + 1, []])


class ScriptedEndpoint:
    """An endpoint in front of the local chain that forwards every request, keeps a copy, and can be told to lie.

    `timestamp_shift`, while not zero, is added to the timestamp of every block header the endpoint
    returns: it then shows blocks dated later than the chain's own.
    """

    def __init__(self, upstream):
        self.requests = []        # (this machine's clock when the request arrived, the request as text)
        self.timestamp_shift = 0
        endpoint, forward = self, http_rpc(upstream)

        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                body = self.rfile.read(int(self.headers['Content-Length']))
                endpoint.requests.append((time.time(), body.decode()))
                request = json.loads(body)
                try:
                    answer = dict(jsonrpc='2.0', id=request['id'],
                                  result=endpoint.answer(request['method'], request['params'], forward))
                except Exception as error:   # the chain's own refusal, passed on as the chain gave it
                    refusal = error.args[0] if error.args and type(error.args[0]) is dict else dict(
                        code=-32000, message=str(error))
                    answer = dict(jsonrpc='2.0', id=request['id'], error=refusal)
                reply = json.dumps(answer).encode()
                self.send_response(200)
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(reply)))
                self.end_headers()
                self.wfile.write(reply)

            def log_message(self, *args):
                pass

        self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.url = f'http://127.0.0.1:{self.server.server_address[1]}'
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def answer(self, method, params, forward):
        """The result this endpoint gives for one request; `forward(method, params)` asks the chain."""
        return self.shown(method, forward(method, params))

    def shown(self, method, result):
        if self.timestamp_shift and method in ('eth_getBlockByNumber', 'eth_getBlockByHash') and result:
            result = copy.copy(result)
            result['timestamp'] = hex(int(result['timestamp'], 16) + self.timestamp_shift)
        return result

    def calls(self, to):
        """The data of every `eth_call` to the address `to` that came through, in order."""
        found = []
        for _, text in self.requests:
            request = json.loads(text)
            if request['method'] == 'eth_call' and int(request['params'][0].get('to', '0x0'), 16) == int(to, 16):
                found.append(request['params'][0]['data'])
        return found

    def raw_transactions(self):
        """(clock, raw transaction) of every `eth_sendRawTransaction` that came through, in order."""
        return [(at, json.loads(text)['params'][0]) for at, text in self.requests
                if json.loads(text)['method'] == 'eth_sendRawTransaction']

    def close(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


def write_settings(directory, endpoints, *, wait=(0, 0), name='settings.json', proof_margin=None,
                   block_gas_limit=None):
    """A copy of the local chain's settings file naming `endpoints`, a list of (address, trusted). The proof
    margin in seconds and the gas limit of the chain's one kind of block are the file's own unless given."""
    settings = json.loads(LOCAL_SETTINGS.read_text())
    settings['endpoints'] = [dict(url=url, operator='the local-chain script', trusted=trusted)
                             for url, trusted in endpoints]
    settings['miner']['start_wait_seconds'] = dict(min=wait[0], max=wait[1])
    if proof_margin is not None:
        settings['miner']['proof_margin_seconds'] = proof_margin
    if block_gas_limit is not None:
        settings['block_kinds'][0]['gas_limit'] = block_gas_limit
    path = Path(directory) / name
    path.write_text(json.dumps(settings, indent=2))
    return path


class Miner:
    """One run of a miner program: its sending address, its steps as they are printed, this machine's clock
    when each arrived, and all it printed. `options` are added to the command; `wei` funds the sending address."""

    def __init__(self, chain, directory, *, settings, mine, recipient, computer, name='miner', program=PROGRAM,
                 options=(), wei=10 ** 18):
        directory = Path(directory) / name
        directory.mkdir()
        key = secrets.token_bytes(32)
        from eth_account import Account
        self.sender = Account.from_key(key).address
        chain.fund(self.sender, wei)
        key_file = directory / 'sending-key'
        key_file.write_text('0x' + key.hex())
        key_file.chmod(0o600)
        self.values = directory / 'values'
        self.steps, self.at, self.text = [], [], ''
        self.command = [PYTHON, '-B', str(program), '--settings', str(settings), '--mine', mine,
                        '--recipient', recipient, '--sending-key-file', str(key_file),
                        '--computer', str(computer), '--dir', str(self.values), '--poll-seconds', '0.2', *SHORT,
                        *options]
        self.process = subprocess.Popen(self.command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                        cwd=directory)
        self._arrived = threading.Condition()
        self._reader = threading.Thread(target=self._read, daemon=True)
        self._reader.start()

    def _read(self):
        for line in self.process.stdout:
            with self._arrived:
                self.text += line
                self.at.append(time.time())
                try:
                    self.steps.append(json.loads(line))
                except ValueError:
                    self.steps.append(dict(step='not_json', text=line))
                self._arrived.notify_all()

    def wait_for(self, wanted, timeout=120):
        """The first step for which `wanted(step)` holds; an error if the program ends or time runs out first."""
        end, examined = time.time() + timeout, 0
        with self._arrived:
            while True:
                for step in self.steps[examined:]:
                    if wanted(step):
                        return step
                examined = len(self.steps)
                if self.process.poll() is not None and not self._reader.is_alive() and examined == len(self.steps):
                    raise AssertionError(f'the miner ended without the awaited step:\n{self.text}')
                if time.time() > end:
                    raise AssertionError(f'the awaited step did not come in {timeout} seconds:\n{self.text}')
                self._arrived.wait(.2)

    def finish(self, timeout=180):
        """Wait for the program to end; return its exit status."""
        try:
            self.process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.close()
            raise AssertionError(f'the miner did not end in {timeout} seconds:\n{self.text}')
        self._reader.join()
        return self.process.returncode

    def restart(self, graceful=False):
        """Start the program again with the same command, key and directory, after it has ended (`graceful`) or
        after killing it outright, with no chance to tidy up. The steps of every run are kept, in order; the index
        of the first step of each later run is in `restarts`."""
        if graceful:
            self.process.wait(timeout=60)
        self.close()
        self.restarts = getattr(self, 'restarts', []) + [len(self.steps)]
        self.process = subprocess.Popen(self.command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                        cwd=self.values.parent)
        self._reader = threading.Thread(target=self._read, daemon=True)
        self._reader.start()

    def named(self, name):
        return [step for step in self.steps if step.get('step') == name]

    def sent(self, action):
        return [step for step in self.named('sent') if step['action'] == action]

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()
        self._reader.join()
        self.process.stdout.close()


def main():
    recipient = address_of('perp_miner_local_chain: a recipient nobody holds a key for')
    with tempfile.TemporaryDirectory(prefix='perp-miner-local-') as directory, LocalChain() as chain:
        creation_code, computer = build_contracts(), build_miner(Path(directory) / 'build')
        mine, token = chain.deploy_mine(creation_code, squarings=2 ** 20, rounds=64, work_window=10,
                                        proof_window=14, budget=10 ** 21 + 1)
        miner = Miner(chain, directory, settings=write_settings(directory, [(chain.url, True)]), mine=mine,
                      recipient=recipient, computer=computer)
        try:
            status = miner.finish()
        finally:
            miner.close()
        print(json.dumps(dict(exit_status=status, steps=miner.steps, mine=mine, token=token, recipient=recipient,
                              epoch=chain.epoch(mine, 1) | dict(
                                  (name, '0x' + value.hex()) for name, value in chain.epoch(mine, 1).items()
                                  if type(value) is bytes),
                              recipient_balance=str(chain.balance_of(token, recipient))), indent=2))
    return status


if __name__ == '__main__':
    sys.exit(main())
