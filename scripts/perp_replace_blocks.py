#!/usr/bin/env python3
"""Local-chain script: replace blocks on a disposable Anvil and print what the chain view reports.

Loopback Anvil only, started here on a free port and stopped here. Transactions go through
eth_sendTransaction from Anvil's built-in unlocked test accounts, so no private key is read,
derived or stored. Nothing in this file can reach a public network: it never takes an endpoint
address, it only talks to the process it started.

    python -B scripts/perp_replace_blocks.py --replace 2
"""
import argparse
from dataclasses import asdict
import json
import secrets
import socket
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from perp_services.chain_view import ChainView, http_rpc
from scripts.perp_miner_local_chain import foundry_tool

ANVIL = foundry_tool('anvil')
LOCAL_CHAIN_ID = 31337


def free_port():
    with socket.socket() as probe:
        probe.bind(('127.0.0.1', 0))
        return probe.getsockname()[1]


class LocalChain:
    """One disposable Anvil. The chain number is a label of this local process only."""

    def __init__(self, *, chain_id=LOCAL_CHAIN_ID, anvil=ANVIL):
        port = free_port()
        self.url = f'http://127.0.0.1:{port}'
        self.rpc = http_rpc(self.url)
        try:
            self.rpc('eth_chainId', [])
        except OSError:
            pass
        else:
            raise RuntimeError('Refusing to replace an existing RPC service')
        # A genesis timestamp nobody else has shows that the process answering is the one started here.
        genesis = 1_600_000_000 + secrets.randbelow(100_000_000)
        self.process = subprocess.Popen(
            [anvil, '--port', str(port), '--chain-id', str(chain_id), '--timestamp', str(genesis), '--silent'],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            for _ in range(200):
                if self.process.poll() is not None:
                    raise RuntimeError('Local Anvil exited')
                try:
                    self.rpc('eth_chainId', [])
                    break
                except OSError:
                    time.sleep(.05)
            first = self.rpc('eth_getBlockByNumber', ['0x0', False])
            if (self.process.poll() is not None or int(self.rpc('eth_chainId', []), 16) != chain_id
                    or int(first['timestamp'], 16) != genesis or int(self.rpc('eth_blockNumber', []), 16) != 0):
                raise RuntimeError('The process started here is not the one answering')
            self.accounts = self.rpc('eth_accounts', [])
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

    def mine(self, blocks=1):
        for _ in range(blocks):
            self.rpc('evm_mine', [])

    def height(self):
        return int(self.rpc('eth_blockNumber', []), 16)

    def block_hash(self, number):
        return self.rpc('eth_getBlockByNumber', [hex(number), False])['hash']

    def transfer(self, to, wei):
        """Send `wei` from the first unlocked test account; return (transaction hash, height included at)."""
        sent = self.rpc('eth_sendTransaction', [{'from': self.accounts[0], 'to': to, 'value': hex(wei)}])
        for _ in range(200):
            receipt = self.rpc('eth_getTransactionReceipt', [sent])
            if receipt is not None:
                return sent, int(receipt['blockNumber'], 16)
            time.sleep(.02)
        raise RuntimeError('Local transfer was not included')

    def replace_blocks(self, depth):
        """Replace the latest `depth` blocks with empty ones; their transactions are dropped."""
        self.rpc('anvil_reorg', [depth, []])


def reported(view, recipient, sent):
    """The chain view's reported state as plain data."""
    read = view.read([('eth_getBalance', [recipient])])
    return dict(tip=asdict(view.tip), read=asdict(read), transaction=asdict(view.transaction(sent)),
                replacements=[asdict(notice) for notice in view.replacements],
                historical_reads=view.historical_reads)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--replace', type=int, default=2, help='how many of the latest blocks to replace')
    parser.add_argument('--confirmation-depth', type=int, default=None)
    args = parser.parse_args(argv)
    recipient = '0x' + '00' * 18 + 'be03'
    with LocalChain() as chain:
        view = ChainView(chain.rpc, confirmation_depth=args.confirmation_depth)
        chain.mine(args.replace)
        sent, _ = chain.transfer(recipient, 7)
        before = reported(view, recipient, sent)
        chain.replace_blocks(args.replace)
        after = reported(view, recipient, sent)
    print(json.dumps(dict(chain_id=view.chain_id, confirmation_depth=view.confirmation_depth,
                          before_replacement=before, after_replacement=after), indent=2))


if __name__ == '__main__':
    main()
