"""The reference miner mining one epoch on a local chain by its own transactions (ticket 40).

Through the local-chain script `scripts/perp_miner_local_chain.py`: a disposable Anvil that produces a block every
second, a mine deployed on it with short windows and the test modulus, and the miner program run as one command.
Every expectation is read from the miner's JSON output or from the chain by the test itself; what the miner must
not disclose is taken from the proof the chain accepted and from the Python reference model, with which the miner
shares no code; the waits are computed here from the specification's formula.

The modulus is the test modulus, whose factors are public, and every key is made from random bytes for one run. A
passing run authorizes no deployment, signing or use of capital.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

from eth_abi import decode, encode
from eth_utils import keccak

from perp_reference import mining as reference
from scripts.perp_miner_local_chain import (
    CLAIM_VERIFIED, EPOCH_STARTED, LOCAL_CHAIN_ID, MODULUS, PROGRAM, PROOF_TYPE, SEED_FIXED, ZERO_ADDRESS,
    LocalChain, Miner, ScriptedEndpoint, address_of, build_contracts, build_miner, selector, write_settings)

ROOT = pathlib.Path(__file__).resolve().parent.parent
SQUARINGS = 2 ** 20                 # about a second and a half of computing on this machine
ROUNDS = 64
WORK_WINDOW = 10
PROOF_WINDOW = 14
BUDGET = 10 ** 21 + 1               # odd, so that a division by two drops a remainder
WINDOW = 17                         # "longer than 16 hex digits", as the miner's own disclosure test reads it
PROVE = selector(f'prove({PROOF_TYPE})')

CREATION_CODE = None
COMPUTER = None


def setUpModule():
    """Compile contracts; the existing World fixture builds its C worker only when used."""
    global CREATION_CODE
    CREATION_CODE = build_contracts()


def discloses(text, withheld):
    """Whether any run of hex digits in `text` holds 17 digits in a row of one of the withheld values."""
    windows = {value[start:start + WINDOW] for value in withheld for start in range(len(value) - WINDOW + 1)}
    return any(run[start:start + WINDOW] in windows
               for run in map(str.lower, re.findall(r'[0-9a-fA-F]+', text))
               for start in range(len(run) - WINDOW + 1))


def derived_wait(recipient, epoch, least, most):
    """The wait rule as the miner's README states it: least + (hash(recipient ‖ epoch number) mod the range)."""
    digest = keccak(bytes.fromhex(recipient[2:]) + epoch.to_bytes(32, 'big'))
    return least + int.from_bytes(digest, 'big') % (most - least + 1)


class World:
    """One local chain with a mine on it, and whatever a scenario starts against it; `close` stops all of it."""

    def __init__(self, label, *, seconds_ahead=0, wait=(0, 0), squarings=SQUARINGS, work_window=WORK_WINDOW):
        global COMPUTER
        if COMPUTER is None:
            build = tempfile.mkdtemp(prefix='perp-miner-local-build-')
            unittest.addModuleCleanup(shutil.rmtree, build, ignore_errors=True)
            COMPUTER = build_miner(build)
        self.wait, self.squarings, self._closing = wait, squarings, []
        self.dir = tempfile.mkdtemp(prefix='perp-miner-local-')
        self._closing.append(lambda: shutil.rmtree(self.dir, ignore_errors=True))
        self.chain = LocalChain(seconds_ahead=seconds_ahead)
        self._closing.append(self.chain.close)
        try:
            self.mine, self.token = self.chain.deploy_mine(
                CREATION_CODE, squarings=squarings, rounds=ROUNDS, work_window=work_window,
                proof_window=PROOF_WINDOW, budget=BUDGET)
        except BaseException:
            self.close()
            raise
        self.recipient = address_of(f'{label}: a recipient nobody holds a key for')

    def close(self):
        while self._closing:
            self._closing.pop()()

    def endpoint(self):
        endpoint = ScriptedEndpoint(self.chain.url)
        self._closing.append(endpoint.close)
        return endpoint

    def start(self, endpoints, *, recipient=None, name='miner', mine=None):
        settings = write_settings(self.dir, endpoints, wait=self.wait, name=f'{name}-settings.json')
        miner = Miner(self.chain, self.dir, settings=settings, mine=mine or self.mine,
                      recipient=recipient or self.recipient, computer=COMPUTER, name=name)
        self._closing.append(miner.close)
        return miner

    def started_and_seeded(self, number):
        """The transactions that started epoch `number` and fixed its seed, as the chain's events name them."""
        topic = '0x' + number.to_bytes(32, 'big').hex()
        (started,) = [log for log in self.chain.logs(self.mine, EPOCH_STARTED) if log['topics'][1] == topic]
        (seeded,) = [log for log in self.chain.logs(self.mine, SEED_FIXED) if log['topics'][1] == topic]
        return self.chain.transaction(started['transactionHash']), self.chain.transaction(seeded['transactionHash'])

    def proofs_sent_by(self, miner):
        return [sent for sent in self.chain.transactions_from(miner.sender) if sent['input'].startswith(PROVE)]


class LocalChainCase(unittest.TestCase):
    def world(self, **settings):
        world = World(self.id(), **settings)
        self.addCleanup(world.close)
        return world

    def assert_done(self, miner):
        self.assertEqual(miner.finish(), 0, miner.text)
        self.assertEqual(miner.steps[-1], {'step': 'done'}, miner.text)

    def assert_no_proof_was_sent(self, world, miner):
        self.assertEqual(miner.finish(), 2, miner.text)
        refusal = miner.steps[-1]
        self.assertEqual((refusal['step'], refusal['code'], refusal['sent']),
                         ('refused', 'outside_proof_window', 'nothing_sent'), miner.text)
        self.assertEqual(miner.sent('prove'), [])
        self.assertEqual(miner.named('released'), [])
        self.assertEqual(world.proofs_sent_by(miner), [])
        self.assertEqual(world.chain.logs(world.mine, CLAIM_VERIFIED), [])
        # The epoch's proof window did close on the chain, with the miner's commitment recorded in it. The miner
        # may have stopped by its own clock a moment before the chain's next block.
        epoch = world.chain.epoch(world.mine, 1)
        for _ in range(50):
            if int(world.chain.block()['timestamp'], 16) >= epoch['proof_deadline']:
                break
            time.sleep(.1)
        self.assertGreaterEqual(int(world.chain.block()['timestamp'], 16), epoch['proof_deadline'])
        self.assertEqual(world.proofs_sent_by(miner), [])
        (committed,) = miner.named('committed')
        self.assertTrue(world.chain.call(world.mine, 'commitmentRecorded(uint256,bytes32)', ['uint256', 'bytes32'],
                                         [1, bytes.fromhex(committed['commitment'][2:])], ['bool'])[0])


class CostJournalUnitTests(unittest.TestCase):
    """Synthetic transport/files only; run via BaseTestSuite to omit module compiler setup."""
    HASH = '0x' + 'ab' * 32

    def chain(self, *, status='0x1', price='0x7', raw=True):
        chain = LocalChain.__new__(LocalChain)
        chain.accounts = ['0x' + '11' * 20]
        receipt = {'status': status, 'transactionHash': self.HASH, 'gasUsed': '0x3'}
        if price is not None:
            receipt['effectiveGasPrice'] = price
        calls = []
        def rpc(method, args):
            calls.append((method, args))
            if method == 'eth_sendTransaction':
                return self.HASH
            if method == 'eth_getTransactionReceipt':
                return receipt
            if method == 'eth_getTransactionByHash':
                if raw == 'error':
                    raise OSError('synthetic raw reader unavailable')
                return {'hash': self.HASH, 'input': '0x1234', 'value': '0x9'} if raw else None
            raise AssertionError(f'Unexpected fake RPC method {method}')
        chain.rpc = rpc
        return chain, receipt, calls

    def rows(self, path):
        return [json.loads(line) for line in path.read_text().splitlines()]

    def journal(self, path):
        from coremine.local_demo import CostJournal
        return CostJournal(path, 'synthetic-config.json')

    def test_mined_refusal_keeps_runtimeerror_message_hash_and_actual_receipt(self):
        chain, receipt, calls = self.chain(status='0x0')
        request = {'to': '0x' + '22' * 20, 'data': '0x1234'}
        with self.assertRaises(RuntimeError) as refused:
            chain.send(request)
        self.assertEqual(str(refused.exception), f'Local transaction was refused: {request}')
        self.assertEqual(refused.exception.transaction_hash, self.HASH)
        self.assertEqual(refused.exception.receipt, receipt)
        self.assertEqual([method for method, _ in calls], ['eth_sendTransaction', 'eth_getTransactionReceipt'])

    def test_default_success_keeps_original_receipt_and_no_extra_reads(self):
        chain, receipt, calls = self.chain()
        self.assertIs(chain.send({'data': '0x1234'}), receipt)
        self.assertEqual([method for method, _ in calls], ['eth_sendTransaction', 'eth_getTransactionReceipt'])

    def test_success_and_actual_fee_value_are_durable_before_later_abort(self):
        chain, receipt, _ = self.chain()
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            with self.assertRaisesRegex(ValueError, 'synthetic later abort'):
                with self.journal(path) as journal:
                    chain.transaction_observer = journal.observe
                    journal.context('deploy', cycle=None, epoch=None)
                    self.assertIs(chain.send({'data': '0x1234'}), receipt)
                    self.assertEqual(self.rows(path)[-1]['kind'], 'transaction_details')
                    raise ValueError('synthetic later abort')
            rows = self.rows(path)
            mined = next(row for row in rows if row['kind'] == 'mined')
            self.assertEqual((mined['category'], mined['action'], mined['status'], mined['fee_wei']),
                             ('setup', 'deploy', 'succeeded', '21'))
            details = next(row for row in rows if row['kind'] == 'transaction_details')
            self.assertEqual(details['native_value_wei'], '9')
            self.assertIsNone(details['native_deposit_wei'])
            self.assertIsNone(details['native_refund_wei'])
            self.assertEqual(rows[-1]['kind'], 'run_aborted')
            self.assertEqual([row['sequence'] for row in rows], list(range(len(rows))))
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)

    def test_mined_failed_receipt_persists_with_unknown_price_and_raw_transaction(self):
        chain, receipt, calls = self.chain(status='0x0', price=None, raw=False)
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            with self.assertRaises(RuntimeError) as refused:
                with self.journal(path) as journal:
                    chain.transaction_observer = journal.observe
                    journal.context('prove', cycle=1, epoch=3)
                    chain.send({'data': '0x1234'})
            self.assertEqual(refused.exception.receipt, receipt)
            rows = self.rows(path)
            mined = next(row for row in rows if row['kind'] == 'mined')
            self.assertEqual((mined['status'], mined['category'], mined['epoch']), ('failed', 'failure', 3))
            self.assertIsNone(mined['fee_wei'])
            details = next(row for row in rows if row['kind'] == 'transaction_details')
            self.assertIsNone(details['transaction'])
            self.assertIsNone(details['native_value_wei'])
            self.assertEqual(rows[-1]['kind'], 'run_aborted')
            self.assertEqual(sum(method == 'eth_sendTransaction' for method, _ in calls), 1)

    def test_raw_reader_failure_cannot_replace_original_mined_refusal(self):
        chain, receipt, _ = self.chain(status='0x0', raw='error')
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            with self.assertRaises(RuntimeError) as refused:
                with self.journal(path) as journal:
                    chain.transaction_observer = journal.observe
                    journal.context('collect', cycle=0, epoch=1)
                    chain.send({'data': '0x1234'})
            self.assertEqual(refused.exception.receipt, receipt)
            details = next(row for row in self.rows(path) if row['kind'] == 'transaction_details')
            self.assertIsNone(details['transaction'])
            self.assertIn('synthetic raw reader unavailable', details['read_error'])

    def test_capture_failure_does_not_hide_an_actual_mined_refusal(self):
        chain, receipt, _ = self.chain(status='0x0')
        def observer(_chain, kind, _data):
            if kind == 'mined':
                raise OSError('synthetic journal full')
        chain.transaction_observer = observer
        with self.assertRaises(RuntimeError) as refused:
            chain.send({'data': '0x1234'})
        self.assertEqual(refused.exception.receipt, receipt)
        self.assertIn('synthetic journal full', str(refused.exception.observation_error))

    def test_submitted_hash_survives_later_receipt_transport_failure_without_retry(self):
        chain, _, calls = self.chain()
        original = chain.rpc
        def interrupted(method, args):
            if method == 'eth_getTransactionReceipt':
                raise OSError('synthetic receipt disconnect')
            return original(method, args)
        chain.rpc = interrupted
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            with self.assertRaisesRegex(OSError, 'synthetic receipt disconnect'):
                with self.journal(path) as journal:
                    chain.transaction_observer = journal.observe
                    journal.context('advance', cycle=0, latest_epoch_before=1)
                    chain.send({'data': '0x1234'})
            rows = self.rows(path)
            submitted = next(row for row in rows if row['kind'] == 'submitted')
            self.assertEqual(submitted['transaction_hash'], self.HASH)
            self.assertFalse(any(row['kind'] == 'mined' for row in rows))
            self.assertEqual(rows[-1]['kind'], 'run_aborted')
            self.assertEqual(sum(method == 'eth_sendTransaction' for method, _ in calls), 1)

    def test_intent_only_abort_is_unknown_and_existing_journal_is_never_overwritten(self):
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            with self.assertRaisesRegex(OSError, 'synthetic submit disconnect'):
                with self.journal(path) as journal:
                    journal.context('commit', cycle=0, epoch=1)
                    journal.observe(None, 'intent', {'request': {'data': '0x1234'}})
                    raise OSError('synthetic submit disconnect')
            original = path.read_bytes()
            self.assertEqual([row['kind'] for row in self.rows(path)], ['run_started', 'intent', 'run_aborted'])
            with self.assertRaises(FileExistsError):
                with self.journal(path):
                    self.fail('must refuse an existing journal')
            self.assertEqual(path.read_bytes(), original)

    def test_record_order_is_fsynced_before_transport_and_all_action_categories_are_retained(self):
        chain, _, _ = self.chain()
        original_rpc = chain.rpc
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            def ordered_rpc(method, args):
                expected = {'eth_sendTransaction': 'intent', 'eth_getTransactionReceipt': 'submitted',
                            'eth_getTransactionByHash': 'mined'}
                self.assertEqual(self.rows(path)[-1]['kind'], expected[method])
                return original_rpc(method, args)
            chain.rpc = ordered_rpc
            with patch('coremine.local_demo.os.fsync', wraps=os.fsync) as synced:
                with self.journal(path) as journal:
                    chain.transaction_observer = journal.observe
                    for action in ('deploy', 'advance', 'commit', 'prove', 'collect'):
                        journal.context(action, cycle=0, epoch=1)
                        chain.send({'data': '0x1234'})
                self.assertEqual(synced.call_count, 23)  # directory+header+5*(intent/hash/receipt/details)+complete
            mined = [row for row in self.rows(path) if row['kind'] == 'mined']
            self.assertEqual([row['action'] for row in mined], ['deploy', 'advance', 'commit', 'prove', 'collect'])
            self.assertEqual([row['category'] for row in mined], ['setup'] + ['execution'] * 4)

    def test_default_demo_dispatch_has_no_journal_or_new_output_contract(self):
        from coremine import local_demo
        expected = {'original-result': True}
        with patch.object(local_demo, '_run', return_value=expected) as original, \
             patch.object(local_demo, 'CostJournal', side_effect=AssertionError('journal must be opt-in')):
            self.assertIs(local_demo.run('synthetic-config.json'), expected)
            original.assert_called_once_with('synthetic-config.json')

    def test_abort_record_failure_retains_original_exception(self):
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / 'cost.jsonl'
            with self.assertRaisesRegex(ValueError, 'original failure') as original:
                with self.journal(path) as journal:
                    broken = patch.object(journal, 'record', side_effect=OSError('synthetic disk full'))
                    broken.start()
                    self.addCleanup(broken.stop)
                    raise ValueError('original failure')
            self.assertEqual(str(original.exception), 'original failure')
            self.assertIn('synthetic disk full', str(original.exception.__notes__))


class ManyItemsReceiptTests(unittest.TestCase):
    """Committed logs from an owned node, separate from Foundry's reverted-frame debug logs.

    T16/R8/public modulus and the low-minimum fixture match the isolation test, not full-work
    gas qualification. Deployment address, seed, caller, transaction warmth and boundary are
    this Anvil run's own. In particular, 682000 is not a cross-runtime expected boundary.
    """
    SKIPPED = '0x' + keccak(text='ProofSkipped(uint256,address,uint256,bytes4)').hex()

    def outcomes(self, logs, mine, epoch, recipients, submitter):
        outcomes = [[] for _ in recipients]
        for log in logs:
            if log['address'].lower() != mine.lower() or log['topics'][0] not in (CLAIM_VERIFIED, self.SKIPPED):
                continue
            self.assertGreaterEqual(len(log['topics']), 3)
            self.assertEqual(int(log['topics'][1], 16), epoch)
            recipient = '0x' + log['topics'][2][-40:]
            self.assertIn(recipient.lower(), [who.lower() for who in recipients])
            index = [who.lower() for who in recipients].index(recipient.lower())
            if log['topics'][0] == CLAIM_VERIFIED:
                self.assertEqual(len(log['topics']), 4)
                tip, actual_submitter = decode(['uint256', 'address'], bytes.fromhex(log['data'][2:]))
                self.assertEqual((tip, int(log['topics'][3], 16)), (0, 0))
                self.assertEqual(actual_submitter.lower(), submitter.lower())
                outcomes[index].append(('done', None))
            else:
                self.assertEqual(len(log['topics']), 3)
                at, reason = decode(['uint256', 'bytes4'], bytes.fromhex(log['data'][2:]))
                self.assertEqual(at, index)
                outcomes[index].append(('skipped', reason))
        self.assertEqual([len(item) for item in outcomes], [1, 1, 1], 'exactly one COMMITTED outcome per item')
        return [item[0] for item in outcomes]

    def test_inner_oog_preserves_prior_claims_and_exactly_one_committed_outcome(self):
        artifacts = ROOT / 'contracts/perp/out/ManyItems.sol'
        low_min = json.loads((artifacts / 'MineThatStartsAnItemWithTooLittleGas.json').read_text())['bytecode']['object']
        frame_code = json.loads((artifacts / 'FrameGas.json').read_text())['bytecode']['object']
        with LocalChain(hardfork='cancun') as chain:
            # Stop interval mining; transactions still automine. No C worker or external endpoint.
            chain.rpc('evm_setIntervalMining', [0])
            chain.rpc('evm_setAutomine', [True])
            fixture_budget = 41_666_666666666666666666
            values = [16, 1000, 1000, fixture_budget, 3, 8, 0]
            deployed = chain.send({'data': low_min + encode(['bytes', 'uint256[7]'],
                [bytes.fromhex(MODULUS[2:]), values]).hex(), 'gas': hex(14_000_000)})
            mine = deployed['contractAddress']
            frame_receipt = chain.send({'data': frame_code, 'gas': hex(2_000_000)})
            frame = frame_receipt['contractAddress']
            token = chain.call(mine, 'token()', returns=['address'])[0]
            advances = [chain.advance(mine), chain.advance(mine)]
            first = chain.epoch(mine, 1)
            self.assertNotEqual(first['seed'], bytes(32))
            chain.rpc('evm_setNextBlockTimestamp', [first['commit_deadline']])
            advances.extend([chain.advance(mine), chain.advance(mine)])
            epoch = chain.epoch(mine, 2)
            self.assertNotEqual(epoch['seed'], bytes(32))
            self.assertEqual(chain.latest_epoch(mine), 2)
            model = reference.Mine(LOCAL_CHAIN_ID, bytes.fromhex(mine[2:]), int(MODULUS, 16), 16, 8, fixture_budget)
            recipients = [address_of(f'owned many-items receipt recipient {i}') for i in range(3)]
            proofs, commits = [], []
            records = reference.Records(model, 2)
            for who in recipients:
                recipient = bytes.fromhex(who[2:])
                proof = reference.prove(model, 2, epoch['seed'], recipient)
                commitment = reference.commitment(reference.work_fingerprint(model, 2, recipient, proof.result),
                                                  0, bytes(20))
                records.record_direct(commitment)
                reference.check_proof(model, 2, epoch['seed'], records, recipient, reference.value(proof.result),
                                      reference.value(proof.proof), proof.hint, 0, bytes(20))
                commits.append(chain.send({'to': mine, 'data': selector('recordCommitment(uint256,bytes32)') +
                    encode(['uint256', 'bytes32'], [2, commitment]).hex(), 'gas': hex(1_000_000)}))
                proofs.append((2, who, reference.value(proof.result), reference.value(proof.proof), proof.hint,
                               0, ZERO_ADDRESS, False, bytes(32), 0, [], b''))
            proof_data = selector(f'proveMany({PROOF_TYPE}[])') + encode([PROOF_TYPE + '[]'], [proofs]).hex()
            evidence, witnesses = [], {}
            built_in_failed = bytes.fromhex(selector('BuiltInOperationFailed()')[2:])
            below_minimum = bytes.fromhex(selector('ItemGasBelowMinimum()')[2:])
            # Same finite grid, but its own cold transaction/caller/seed: no identical-gas claim.
            for gas_given in range(1_200_000, 157_000 - 1, -7_000):
                snapshot = chain.rpc('evm_snapshot', [])
                try:
                    before_claims = [chain.claim(mine, 2, who) for who in recipients]
                    self.assertEqual(before_claims, [(0, 0, ZERO_ADDRESS)] * 3)
                    self.assertEqual(chain.epoch(mine, 2)['count'], 0)
                    self.assertEqual(chain.latest_epoch(mine), 2)
                    chain.rpc('evm_setNextBlockTimestamp', [epoch['commit_deadline']])
                    data = selector('used(address,address,uint256,bytes)') + encode(
                        ['address', 'address', 'uint256', 'bytes'],
                        [ZERO_ADDRESS, mine, gas_given, bytes.fromhex(proof_data[2:])]).hex()
                    before = int(chain.rpc('eth_getBalance', [chain.accounts[0], 'latest']), 16)
                    receipt = chain.send({'to': frame, 'data': data, 'gas': hex(gas_given + 300_000)})
                    sent = chain.transaction(receipt['transactionHash'])
                    self.assertEqual(sent['input'], data)
                    self.assertEqual(sent['to'].lower(), frame.lower())
                    block = chain.block(int(receipt['blockNumber'], 16))
                    self.assertEqual(block['hash'], receipt['blockHash'])
                    outcomes = self.outcomes(receipt['logs'], mine, 2, recipients, frame)
                    claims = [chain.claim(mine, 2, who) for who in recipients]
                    verified = sum(claim[0] == 1 for claim in claims)
                    if gas_given == 1_200_000:
                        self.assertEqual(verified, 3, 'all three genuine proofs pass with gas to spare')
                    for i, ((kind, reason), claim) in enumerate(zip(outcomes, claims)):
                        self.assertEqual(claim, (1 if kind == 'done' else 0, 0, ZERO_ADDRESS))
                        self.assertEqual(chain.balance_of(token, recipients[i]), 0)
                        if kind != 'done':
                            self.assertIn(reason, (bytes(4), built_in_failed, below_minimum))
                    self.assertEqual(chain.epoch(mine, 2)['count'], verified)
                    self.assertEqual(chain.latest_epoch(mine), 3)
                    advanced = chain.epoch(mine, 3)
                    self.assertEqual((advanced['start'], advanced['seed']), (epoch['commit_deadline'], bytes(32)))
                    started = [log for log in receipt['logs'] if log['address'].lower() == mine.lower()
                               and log['topics'][0] == EPOCH_STARTED]
                    self.assertEqual(len(started), 1)
                    self.assertEqual(int(started[0]['topics'][1], 16), 3)
                    self.assertEqual(chain.call(mine, 'seededCount()', returns=['uint256'])[0], 2)
                    self.assertEqual(chain.call(token, 'totalSupply()', returns=['uint256'])[0], 0)
                    self.assertEqual(chain.call(token, 'minedTotal()', returns=['uint256'])[0], 0)
                    fee = int(receipt['gasUsed'], 16) * int(receipt['effectiveGasPrice'], 16)
                    self.assertEqual(before - int(chain.rpc('eth_getBalance', [chain.accounts[0], 'latest']), 16), fee)
                    record = {'requested_call_gas': gas_given, 'receipt': receipt, 'transaction': sent,
                              'claims_before': before_claims, 'claims': claims, 'count': verified,
                              'advanced_epoch': {key: '0x' + value.hex() if isinstance(value, bytes) else value
                                                 for key, value in advanced.items()},
                              'fee_wei': str(fee), 'payer_before_wei': str(before)}
                    if verified in (1, 2) and any(item == ('skipped', bytes(4)) for item in outcomes):
                        trace = chain.rpc('debug_traceTransaction', [receipt['transactionHash'], {'tracer': 'callTracer'}])
                        pending, inner_oog = [trace], []
                        while pending:
                            call = pending.pop()
                            pending.extend(call.get('calls', []))
                            if (call.get('from', '').lower() == mine.lower() and call.get('to', '').lower() == mine.lower()
                                    and call.get('input', '').startswith(selector(f'proveItem({PROOF_TYPE},address)'))
                                    and 'out of gas' in call.get('error', '').lower()):
                                inner_oog.append(call)
                        self.assertTrue(inner_oog, 'the actual nested proof call, not just a skip, ran out of gas')
                        self.assertEqual([claim[0] for claim in claims], [1] * verified + [0] * (3 - verified))
                        record['trace'] = trace
                        witnesses[verified] = record
                    evidence.append(record)
                finally:
                    self.assertTrue(chain.rpc('evm_revert', [snapshot]))
                if len(witnesses) == 2:
                    break
            self.assertEqual(set(witnesses), {1, 2}, 'real inner OOG after one AND two earlier successes')
            original = witnesses[2]['receipt']['logs']
            success = next(log for log in original if log['topics'][0] == CLAIM_VERIFIED)
            skip = next(log for log in original if log['topics'][0] == self.SKIPPED)
            for altered in (original + [success], original + [skip], [log for log in original if log is not skip]):
                with self.assertRaises(AssertionError):
                    self.outcomes(altered, mine, 2, recipients, frame)
            contradiction = dict(success, topics=success['topics'][:2] + [skip['topics'][2]] + success['topics'][3:])
            with self.assertRaises(AssertionError):
                self.outcomes(original + [contradiction], mine, 2, recipients, frame)
            print(json.dumps({'scope': 'owned-local-many-items-committed-receipts', 'T': 16, 'R': 8,
                              'modulus': MODULUS, 'mine': mine, 'frame': frame, 'seed': '0x' + epoch['seed'].hex(),
                              'chain_id': LOCAL_CHAIN_ID, 'budget': str(fixture_budget), 'era_length': 3,
                              'setup_receipts': [deployed, frame_receipt, *advances, *commits], 'records': evidence,
                              'witness_call_gas': {str(n): row['requested_call_gas'] for n, row in witnesses.items()}}))


class OneEpochTests(LocalChainCase):
    """One miner, one command, nothing started before it; every request it makes goes through a recording endpoint."""

    @classmethod
    def setUpClass(cls):
        cls.shared = World(cls.__name__)
        cls.addClassCleanup(cls.shared.close)
        cls.endpoint = cls.shared.endpoint()
        cls.miner = cls.shared.start([(cls.endpoint.url, True)])
        cls.status = cls.miner.finish()

    def setUp(self):
        self.assertEqual(self.status, 0, self.miner.text)
        self.chain, self.mine, self.recipient = self.shared.chain, self.shared.mine, self.shared.recipient

    def proving_transaction(self):
        (sent,) = self.miner.sent('prove')
        return self.chain.transaction(sent['transaction'])

    def test_the_recipient_holds_the_stored_budget_and_the_claim_was_verified_with_a_tip_of_zero(self):
        self.assertEqual(self.miner.steps[-1], {'step': 'done'})
        epoch = self.chain.epoch(self.mine, 1)
        self.assertEqual((epoch['budget'], epoch['count']), (BUDGET, 1))
        (verified,) = self.chain.logs(self.mine, CLAIM_VERIFIED)
        tip, _ = decode(['uint256', 'address'], bytes.fromhex(verified['data'][2:]))
        self.assertEqual((int(verified['topics'][2], 16), tip, int(verified['topics'][3], 16)),
                         (int(self.recipient, 16), 0, int(ZERO_ADDRESS, 16)))
        self.assertEqual(self.chain.claim(self.mine, 1, self.recipient), (2, 0, ZERO_ADDRESS))
        self.assertEqual(self.chain.balance_of(self.shared.token, self.recipient), 1_000_000_000_000_000_000_001)
        (collected,) = self.miner.named('collected')
        self.assertEqual((collected['epoch'], collected['reward'], collected['recipient_balance']),
                         (1, '1000000000000000000001', '1000000000000000000001'))

    def test_with_no_epoch_running_the_miner_starts_one_and_fixes_its_seed_in_the_next_block(self):
        started, seeded = self.shared.started_and_seeded(1)
        self.assertEqual((started['from'].lower(), seeded['from'].lower()), (self.miner.sender.lower(),) * 2)
        self.assertEqual((started['input'], seeded['input']), (selector('advance()'),) * 2)
        self.assertEqual(int(seeded['blockNumber'], 16), int(started['blockNumber'], 16) + 1)
        self.assertEqual([step['transaction'] for step in self.miner.sent('advance')][:2],
                         [started['hash'], seeded['hash']])

    def test_the_recipient_is_given_as_an_address_and_only_the_sending_key_is_ever_loaded(self):
        self.assertEqual(self.miner.command.count(self.recipient), 1)
        self.assertEqual([option for option in self.miner.command if option.startswith('--') and 'key' in option],
                         ['--sending-key-file'])
        usage = subprocess.run([sys.executable, '-B', str(PROGRAM), '--help'], capture_output=True, text=True).stdout
        self.assertEqual(sorted(set(re.findall(r'--[a-z-]*key[a-z-]*', usage))), ['--sending-key-file'])
        self.assertNotEqual(self.miner.sender.lower(), self.recipient.lower())
        (described,) = self.miner.named('mine')
        self.assertEqual((described['recipient'].lower(), described['sender'].lower(),
                          described['recipient_key_loaded']),
                         (self.recipient.lower(), self.miner.sender.lower(), False))
        # Every transaction of the run is the sender's; the recipient's address never sent one.
        self.assertEqual(len(self.chain.transactions_from(self.miner.sender)), len(self.miner.named('sent')))
        self.assertEqual(self.chain.transactions_from(self.recipient), [])

    def test_the_start_of_the_next_epoch_is_sent_as_advance_and_never_carried_by_the_proof(self):
        proving = self.proving_transaction()
        self.assertEqual(proving['input'][:10], PROVE)
        started, _ = self.shared.started_and_seeded(2)
        self.assertEqual(started['input'], selector('advance()'))
        self.assertEqual(started['from'].lower(), self.miner.sender.lower())
        self.assertLess(int(started['blockNumber'], 16), int(proving['blockNumber'], 16))
        receipt = self.chain.rpc('eth_getTransactionReceipt', [proving['hash']])
        self.assertEqual([log['topics'][0] for log in receipt['logs']], [CLAIM_VERIFIED])

    def test_nothing_printed_and_no_request_before_the_commitment_deadline_holds_the_fingerprint_or_the_result(self):
        proof = decode([PROOF_TYPE], bytes.fromhex(self.proving_transaction()['input'][10:]))[0]
        y = int.from_bytes(proof[2], 'big')
        model = reference.Mine(LOCAL_CHAIN_ID, bytes.fromhex(self.mine[2:]), int(MODULUS, 16), SQUARINGS, ROUNDS,
                               first_budget=BUDGET)
        w = reference.work_fingerprint(model, 1, bytes.fromhex(self.recipient[2:]), y)
        # The result as the chain accepted it and as the other half, the fingerprint, and the proof value.
        withheld = [proof[2].hex(), reference.value(model.modulus - y).hex(), w.hex(), proof[3].hex()]
        deadline = self.chain.epoch(self.mine, 1)['commit_deadline']

        self.assertFalse(discloses(self.miner.text, withheld), self.miner.text)
        disclosing = [(at, text) for at, text in self.endpoint.requests if discloses(text, withheld)]
        # The search finds the proof where it is: in the simulation of the proving transaction and in that
        # transaction, both after the deadline.
        self.assertEqual([json.loads(text)['method'] for _, text in disclosing],
                         ['eth_estimateGas', 'eth_sendRawTransaction'])
        self.assertGreaterEqual(min(at for at, _ in disclosing), deadline)
        before = [text for at, text in self.endpoint.requests if at < deadline]
        self.assertGreater(len(before), 20)
        self.assertFalse(any(discloses(text, withheld) for text in before))
        # The commitment, which may leave the machine, did so before the deadline.
        (committed,) = self.miner.named('committed')
        self.assertEqual(committed['commitment'],
                         '0x' + reference.commitment(w, 0, bytes(20)).hex())
        self.assertTrue(any(committed['commitment'][2:] in text for text in before))

    def test_the_proof_was_released_on_a_settled_block_at_or_after_the_deadline_seen_through_its_own_endpoint(self):
        (released,) = self.miner.named('released')
        deadline = self.chain.epoch(self.mine, 1)['commit_deadline']
        boundary = self.chain.block(released['boundary_block'])
        self.assertEqual((released['boundary_hash'], released['boundary_timestamp']),
                         (boundary['hash'], int(boundary['timestamp'], 16)))
        self.assertGreaterEqual(released['boundary_timestamp'], deadline)
        self.assertGreaterEqual(released['clock'], deadline)
        self.assertEqual((released['commit_deadline'], released['endpoints'], released['answers']),
                         (deadline, 1, 'unverified'))
        self.assertLess(self.miner.steps.index(released), self.miner.steps.index(self.miner.sent('prove')[0]))

    def test_the_interface_version_is_the_first_thing_read_from_the_mine(self):
        self.assertEqual(self.endpoint.calls(self.mine)[0], selector('INTERFACE_VERSION()'))


class VersionTests(LocalChainCase):
    def test_a_mine_of_another_interface_version_is_refused_before_anything_else_is_read_or_sent(self):
        world = self.world()
        other = address_of('a mine that answers every call with the number 3')
        world.chain.place_code(other, '0x600360005260206000f3')     # MSTORE 3 at 0, RETURN 32 bytes
        endpoint = world.endpoint()
        miner = world.start([(endpoint.url, True)], mine=other)
        self.assertEqual(miner.finish(), 2, miner.text)
        (refusal,) = miner.steps
        self.assertEqual((refusal['step'], refusal['code'], refusal['sent'], refusal['interface_version'],
                          refusal['built_for']), ('refused', 'version_mismatch', 'nothing_sent', 3, 2))
        self.assertEqual(endpoint.calls(other), [selector('INTERFACE_VERSION()')])
        self.assertEqual(endpoint.raw_transactions(), [])
        self.assertEqual(world.chain.transactions_from(miner.sender), [])


class LocalOnlyTests(unittest.TestCase):
    def test_a_settings_file_of_a_chain_with_no_checked_configuration_is_refused_before_the_key_file_is_read(self):
        # Chain 998 has a checked configuration (tests/test_perp_sending_chains.py); 99801 has none.
        done = subprocess.run(
            [sys.executable, '-B', str(PROGRAM), '--settings', str(ROOT / 'perp_services/chains/elysium-testnet.json'),
             '--mine', ZERO_ADDRESS, '--recipient', ZERO_ADDRESS, '--sending-key-file', '/nonexistent/key',
             '--dir', '/nonexistent/values'], capture_output=True, text=True)
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        (refusal,) = map(json.loads, done.stdout.splitlines())
        self.assertEqual((refusal['step'], refusal['code'], refusal['sent']),
                         ('refused', 'not_a_local_chain', 'nothing_sent'))


class StartingTests(LocalChainCase):
    def test_when_another_party_has_started_the_epoch_and_fixed_its_seed_the_miner_does_neither(self):
        world = self.world()
        first = world.chain.advance(world.mine)
        second = world.chain.advance(world.mine)
        miner = world.start([(world.chain.url, True)])
        committed = miner.wait_for(lambda step: step['step'] == 'committed')
        miner.close()
        self.assertEqual(committed['epoch'], 1)
        self.assertEqual([step['action'] for step in miner.named('sent')], ['record_commitment'])
        self.assertEqual(miner.named('wait'), [])
        started, seeded = world.started_and_seeded(1)
        self.assertEqual((started['hash'], seeded['hash']), (first['transactionHash'], second['transactionHash']))
        self.assertEqual([sent['input'][:10] for sent in world.chain.transactions_from(miner.sender)],
                         [selector('recordCommitment(uint256,bytes32)')])

    def test_of_two_miners_started_together_the_one_with_the_shorter_wait_starts_and_the_other_sends_nothing(self):
        least, most = 0, 6
        world = self.world(wait=(least, most))
        # Two recipients by their waits for epoch 1, computed here: one waits nothing, the other at least four
        # seconds. Both wait at most two seconds before epoch 2, which whoever proves first has to start.
        candidates = [address_of(f'two miners, recipient {index}') for index in range(400)]
        quick = [r for r in candidates if derived_wait(r, 2, least, most) <= 2]
        early = next(r for r in quick if derived_wait(r, 1, least, most) == 0)
        late = next(r for r in quick if derived_wait(r, 1, least, most) >= 4)
        first = world.start([(world.chain.url, True)], recipient=early, name='early')
        second = world.start([(world.chain.url, True)], recipient=late, name='late')
        self.assert_done(first)
        self.assert_done(second)

        for miner, recipient in ((first, early), (second, late)):
            (wait,) = [step for step in miner.named('wait') if (step['before'], step['epoch']) == ('start', 1)]
            self.assertEqual(wait['wait_seconds'], derived_wait(recipient, 1, least, most))
        started, seeded = world.started_and_seeded(1)
        self.assertEqual((started['from'].lower(), seeded['from'].lower()), (first.sender.lower(),) * 2)
        # The other miner sent nothing until its commitment.
        self.assertEqual(second.named('sent')[0]['action'], 'record_commitment')
        self.assertEqual(world.chain.transactions_from(second.sender)[0]['input'][:10],
                         selector('recordCommitment(uint256,bytes32)'))

        # Two verified claims share the stored budget, each rounded down.
        epoch = world.chain.epoch(world.mine, 1)
        self.assertEqual((epoch['budget'], epoch['count']), (BUDGET, 2))
        self.assertEqual((world.chain.balance_of(world.token, early), world.chain.balance_of(world.token, late)),
                         (500_000_000_000_000_000_000,) * 2)
        # Epoch 2 was started by an advance() too, whichever of the two sent it.
        self.assertEqual(world.started_and_seeded(2)[0]['input'], selector('advance()'))
        for miner in (first, second):
            receipt = world.chain.rpc('eth_getTransactionReceipt', [miner.sent('prove')[0]['transaction']])
            self.assertNotIn(EPOCH_STARTED, [log['topics'][0] for log in receipt['logs']])


class SeedCheckTests(LocalChainCase):
    def test_a_replaced_starting_block_is_reported_its_saved_values_are_discarded_and_the_work_is_done_again(self):
        world = self.world(squarings=2 ** 21, work_window=12)     # about three seconds of computing
        miner = world.start([(world.chain.url, True)])
        old = miner.wait_for(lambda step: step['step'] == 'seed')
        miner.wait_for(lambda step: step['step'] == 'base')         # the computation is running
        self.assertEqual(world.chain.block(old['start_block'])['hash'], old['start_block_hash'])
        world.chain.replace_blocks_from(old['start_block'])
        self.assertNotEqual(world.chain.block(old['start_block'])['hash'], old['start_block_hash'])
        self.assert_done(miner)

        (changed,) = miner.named('seed_changed')
        self.assertEqual((changed['epoch'], changed['old_seed'], changed['old_start_block_hash']),
                         (1, old['seed'], old['start_block_hash']))
        self.assertNotEqual(changed['seed'], old['seed'])
        first, second = miner.named('result')
        self.assertEqual(changed['discarded_saved_values_file'], first['saved_values_file'])
        self.assertFalse(os.path.exists(first['saved_values_file']))
        self.assertLess(miner.steps.index(first), miner.steps.index(changed))
        self.assertLess(miner.steps.index(changed), miner.steps.index(second))
        self.assertEqual(second['squarings_this_run'], 2 ** 21)
        self.assertNotEqual(second['commitment'], first['commitment'])
        # Only the second commitment was sent, for the seed the chain holds now.
        seed = '0x' + world.chain.epoch(world.mine, 1)['seed'].hex()
        self.assertNotEqual(seed, old['seed'])
        self.assertEqual(miner.named('seed')[-1]['seed'], seed)
        (committed,) = miner.named('committed')
        self.assertEqual(committed['commitment'], second['commitment'])
        self.assertEqual(world.chain.balance_of(world.token, world.recipient), BUDGET)


class ReleaseTests(LocalChainCase):
    """The proof is released only by the computing program's release rule, fed by the comparison of endpoints."""

    def test_two_endpoints_of_which_one_shows_a_block_dated_after_the_deadline_get_no_proof(self):
        world = self.world()
        liar = world.endpoint()
        miner = world.start([(world.chain.url, False), (liar.url, False)])
        miner.wait_for(lambda step: step['step'] == 'committed')
        deadline = world.chain.epoch(world.mine, 1)['commit_deadline']
        liar.timestamp_shift = 3_600
        waiting = miner.wait_for(lambda step: step['step'] == 'waiting' and step['code'] == 'endpoints_disagree')
        # At that moment the scripted endpoint shows a settled block dated after the deadline; the chain does not.
        shown = int(world.chain.block()['timestamp'], 16)
        self.assertLess(shown, deadline)
        self.assertGreaterEqual(shown + liar.timestamp_shift, deadline)
        self.assertEqual((waiting['released'], waiting['sent'], waiting['try_again']),
                         (False, 'nothing_sent', 'next_block'))
        self.assert_no_proof_was_sent(world, miner)
        self.assertEqual({step['code'] for step in miner.named('waiting')}, {'endpoints_disagree'})

    def test_that_endpoint_alone_and_not_marked_as_trusted_gets_no_proof(self):
        world = self.world()
        liar = world.endpoint()
        miner = world.start([(liar.url, False)])
        miner.wait_for(lambda step: step['step'] == 'committed')
        liar.timestamp_shift = 3_600
        waiting = miner.wait_for(lambda step: step['step'] == 'waiting')
        self.assertEqual((waiting['code'], waiting['released'], waiting['sent']),
                         ('endpoint_not_trusted', False, 'nothing_sent'))
        self.assert_no_proof_was_sent(world, miner)
        self.assertEqual({step['code'] for step in miner.named('waiting')}, {'endpoint_not_trusted'})
        self.assertEqual([at for at, raw in liar.raw_transactions() if PROVE[2:] in raw], [])

    def test_with_its_own_clock_before_the_deadline_the_miner_sends_no_proof(self):
        # The chain runs a day ahead of this machine's clock: its deadline passes on every endpoint, settled,
        # while the clock the miner reads for itself is still before it.
        world = self.world(seconds_ahead=86_400)
        miner = world.start([(world.chain.url, True)])
        waiting = miner.wait_for(lambda step: step['step'] == 'waiting' and step['code'] == 'clock_behind')
        deadline = world.chain.epoch(world.mine, 1)['commit_deadline']
        self.assertEqual((waiting['released'], waiting['sent'], waiting['try_again'], waiting['try_again_at']),
                         (False, 'nothing_sent', 'when_clock_reaches_deadline', deadline))
        self.assertGreaterEqual(int(world.chain.block()['timestamp'], 16), deadline)
        self.assert_no_proof_was_sent(world, miner)


if __name__ == '__main__':
    unittest.main()
