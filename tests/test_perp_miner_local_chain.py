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

from eth_abi import decode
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
    """Compiles the contracts in their workspace and builds the computing program into a temporary directory."""
    global CREATION_CODE, COMPUTER
    build = tempfile.mkdtemp(prefix='perp-miner-local-build-')
    unittest.addModuleCleanup(shutil.rmtree, build, ignore_errors=True)
    CREATION_CODE = build_contracts()
    COMPUTER = build_miner(build)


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
    def test_a_settings_file_of_a_public_chain_is_refused_before_the_key_file_is_read(self):
        done = subprocess.run(
            [sys.executable, '-B', str(PROGRAM), '--settings', str(ROOT / 'perp_services/chains/hyperevm-testnet.json'),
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
