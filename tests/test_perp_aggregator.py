"""The reference aggregator, and a miner that commits through it and rebuilds its own path (ticket 50).

Through the local-chain script `scripts/perp_aggregator_local_chain.py`: a disposable Anvil that produces a block
every second, the test mine whose chain layer declares a largest list of leaves, aggregators started as processes
on loopback ports, and the miner program run as one command. The seam is the aggregator's calls over HTTP and the
miner's JSON output; every other expectation is read from the chain by the test itself, and roots and paths are
computed with the Python reference model, with which neither program shares code.

The modulus is the test modulus, whose factors are public, and every key is made from random bytes for one run. A
passing run authorizes no deployment, signing or use of capital.
"""
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

from eth_account import Account
from eth_abi import decode

from perp_reference import mining as reference
from scripts.perp_aggregator_local_chain import (
    AGGREGATOR, MINER, POLICY, Aggregator, BareRootAggregator, Front, ask, build_mine_with_a_leaves_limit,
    deploy_mine, leaves_recorded, submit, through, worthless)
from scripts.perp_miner_local_chain import (EPOCH_STARTED, LOCAL_CHAIN_ID, MODULUS, PROOF_TYPE, SEED_FIXED,
                                            LocalChain, Miner, address_of, build_miner, free_port, selector,
                                            write_settings)

ROOT = pathlib.Path(__file__).resolve().parent.parent
SQUARINGS = 2 ** 20                 # about a second and a half of computing on this machine
ROUNDS = 64
PROOF_WINDOW = 16
BUDGET = 10 ** 21 + 1               # odd, so that a division by two drops a remainder
ZERO_ADDRESS = '0x' + '00' * 20
ADVANCE = selector('advance()')
RECORD_LEAVES = selector('recordLeaves(uint256,bytes32[])')
RECORD_COMMITMENT = selector('recordCommitment(uint256,bytes32)')
PROVE = selector(f'prove({PROOF_TYPE})')
COLLECT = selector('collect(uint256,address)')

CREATION_CODE = None
COMPUTER = None


def setUpModule():
    """Compiles the contracts in their workspace and builds the computing program into a temporary directory."""
    global CREATION_CODE, COMPUTER
    build = tempfile.mkdtemp(prefix='perp-aggregator-build-')
    unittest.addModuleCleanup(shutil.rmtree, build, ignore_errors=True)
    CREATION_CODE = build_mine_with_a_leaves_limit()
    COMPUTER = build_miner(build)


class World:
    """One local chain with a mine on it, and whatever a scenario starts against it; `close` stops all of it."""

    def __init__(self, *, work_window):
        self._closing = []
        self.dir = tempfile.mkdtemp(prefix='perp-aggregator-')
        self._closing.append(lambda: shutil.rmtree(self.dir, ignore_errors=True))
        self.chain = LocalChain()
        self._closing.append(self.chain.close)
        try:
            self.mine, self.token = deploy_mine(self.chain, CREATION_CODE, squarings=SQUARINGS, rounds=ROUNDS,
                                                work_window=work_window, proof_window=PROOF_WINDOW, budget=BUDGET)
            self.settings = write_settings(self.dir, [(self.chain.url, True)])
        except BaseException:
            self.close()
            raise

    def close(self):
        while self._closing:
            self._closing.pop()()

    def aggregator(self, name='aggregator', **policy):
        aggregator = Aggregator(self.chain, self.dir, settings=self.settings, mine=self.mine, name=name, **policy)
        self._closing.append(aggregator.close)
        return aggregator

    def miner(self, name, aggregators, *, wei=10 ** 18, **terms):
        """Gift mining needs no key; a paid tip is consented to by its recipient before computing."""
        recipient = address_of(f'test_perp_aggregator: the recipient of {name}')
        extra = []
        if terms.get('tip', 0):
            # Public disposable fixture key, also supplied to the CLI as a private-mode file.
            signer = Account.from_key((61000 + sum(name.encode())).to_bytes(32, 'big'))
            recipient = signer.address
            key_file = pathlib.Path(self.dir) / f'{name}-recipient-key'
            key_file.write_text('0x' + signer.key.hex())
            key_file.chmod(0o600)
            extra = ['--recipient-key-file', str(key_file)]
        miner = Miner(self.chain, self.dir, settings=self.settings, mine=self.mine, computer=COMPUTER, name=name,
                      recipient=recipient, program=MINER,
                      options=[*through(aggregators, **terms), *extra], wei=wei)
        miner.recipient = miner.command[miner.command.index('--recipient') + 1]
        self._closing.append(miner.close)
        return miner

    def closing(self, service):
        self._closing.append(service.close)
        return service

    def proof_of(self, miner):
        """The proof the miner's sending address put on the chain, as the mine's entry point takes it."""
        (sent,) = [sent for called, sent in self.sent_by(miner.sender) if called == PROVE]
        return decode([PROOF_TYPE], bytes.fromhex(sent['input'][10:]))[0]

    def commitment_of(self, miner, proof):
        """The commitment the reference model forms from the result the chain accepted and the proof's terms."""
        model = reference.Mine(LOCAL_CHAIN_ID, bytes.fromhex(self.mine[2:]), int(MODULUS, 16), SQUARINGS, ROUNDS,
                               first_budget=BUDGET)
        w = reference.work_fingerprint(model, 1, bytes.fromhex(miner.recipient[2:]), int.from_bytes(proof[2], 'big'))
        return reference.commitment(w, proof[5], bytes.fromhex(proof[6][2:]))

    def chain_time(self):
        return int(self.chain.block()['timestamp'], 16)

    def wait_until(self, holds, timeout=60):
        end = time.time() + timeout
        while not holds():
            if time.time() > end:
                raise AssertionError(f'not reached in {timeout} seconds')
            time.sleep(.2)

    def sent_by(self, sender):
        """(first four bytes of the call, the transaction) of every transaction of `sender`, lowest block first."""
        return [(sent['input'][:10], sent) for sent in self.chain.transactions_from(sender)]


class IntakeTests(unittest.TestCase):
    """One aggregator that takes at most five commitments from one source and twelve in all for an epoch."""

    @classmethod
    def setUpClass(cls):
        cls.world = world = World(work_window=40)
        cls.addClassCleanup(world.close)
        cls.aggregator = world.aggregator(
            intake=dict(max_total_bytes=100_000, max_total_count=12, max_per_source=5),
            schedule=dict(posting_interval_seconds=1_000, intake_cutoff_seconds=14, fallback_cutoff_seconds=5))
        cls.url = cls.aggregator.url
        # Nobody else touches this chain: the epoch the terms come to show was started by the aggregator.
        world.wait_until(lambda: (cls.aggregator.terms()['epoch'] or {}).get('number') == 1)
        cls.terms = cls.aggregator.terms()
        cls.flood = [submit(cls.url, 1, worthless(f'flood {index}')) for index in range(6)]
        cls.other = submit(cls.url, 1, worthless('from another source'), source='127.0.0.2')
        cls.again = submit(cls.url, 1, worthless('from another source'), source='127.0.0.2')
        cls.after = cls.aggregator.terms()
        # Beside it, one that requires to be named as payee and takes no tip below five base units.
        cls.strict = world.aggregator('strict', named_payee_required=True, smallest_tip='5', starts_epochs=False)

    def test_the_terms_state_the_bounds_the_schedule_both_cutoffs_and_that_no_payee_need_be_named(self):
        terms = self.terms
        self.assertEqual((terms['chain_id'], int(terms['mine'], 16)), (31337, int(self.world.mine, 16)))
        self.assertEqual(terms['limits'], dict(per='epoch', total_bytes=100_000, total_count=12, per_source=5,
                                               per_recipient=None, reached=[]))
        self.assertEqual(terms['schedule'], dict(posting_interval_seconds=1_000, intake_cutoff_seconds=14,
                                                 fallback_cutoff_seconds=5))
        self.assertIs(terms['named_payee_required'], False)
        self.assertEqual((terms['payee'], terms['smallest_tip']), (self.aggregator.payee, '0'))
        self.assertEqual(terms['records_with'], 'recordLeaves')
        epoch = self.world.chain.epoch(self.world.mine, 1)
        self.assertEqual(terms['epoch']['commit_deadline'], epoch['commit_deadline'])
        self.assertEqual(terms['epoch']['intake_cutoff_at'], epoch['commit_deadline'] - 14)
        self.assertEqual(terms['epoch']['fallback_cutoff_at'], epoch['commit_deadline'] - 5)

    def test_a_flood_from_one_source_is_refused_at_the_bound_with_relayer_limit_reached(self):
        self.assertEqual([answer['code'] for answer in self.flood], ['accepted'] * 5 + ['relayer_limit_reached'])
        refused = self.flood[-1]
        self.assertEqual((refused['limit'], refused['sent']), ('per_source', 'nothing_sent'))

    def test_a_commitment_from_another_source_is_accepted_while_the_first_source_is_at_its_bound(self):
        self.assertEqual((self.other['code'], self.other['sent']), ('accepted', 'nothing_sent'))

    def test_an_exact_duplicate_is_dropped(self):
        self.assertEqual((self.again['code'], self.again['sent']), ('duplicate', 'nothing_sent'))
        self.assertEqual(self.after['epoch']['held'], 6)

    def test_anything_beyond_the_commitment_and_the_declared_tip_and_payee_is_refused(self):
        answer = submit(self.url, 1, worthless('with more'), source='127.0.0.3', work_fingerprint='0x' + '11' * 32)
        self.assertEqual((answer['code'], answer['field']), ('invalid_field', 'work_fingerprint'))
        for field in ('result', 'y', 'proof'):
            self.assertEqual(submit(self.url, 1, worthless('with more'), source='127.0.0.3',
                                    **{field: '0x01'})['code'], 'invalid_field')

    def test_a_commitment_for_an_epoch_that_is_not_the_one_running_is_refused(self):
        self.assertEqual(submit(self.url, 2, worthless('too early'), source='127.0.0.3')['code'],
                         'work_window_closed')

    def test_an_aggregator_that_requires_to_be_named_says_so_in_its_terms_and_declines_another_payee(self):
        strict = self.strict
        self.assertIs(strict.terms()['named_payee_required'], True)
        self.assertEqual(strict.terms()['smallest_tip'], '5')
        elsewhere = address_of('test_perp_aggregator: some other payee')
        declined = submit(strict.url, 1, worthless('names another'), tip='5', payee=elsewhere)
        self.assertEqual((declined['code'], declined['sent'], declined['payee']),
                         ('relayer_declined', 'nothing_sent', strict.payee))
        low = submit(strict.url, 1, worthless('offers too little'), tip='4', payee=strict.payee)
        self.assertEqual((low['code'], low['smallest_tip']), ('relayer_declined', '5'))
        self.assertEqual(submit(strict.url, 1, worthless('names it'), tip='5', payee=strict.payee)['code'],
                         'accepted')

    def test_at_the_total_bound_the_intake_is_full_and_the_terms_say_which_limit_is_reached(self):
        answers = [submit(self.url, 1, worthless(f'filling {index}'), source=f'127.0.1.{index // 4 + 1}')
                   for index in range(7)]
        self.assertEqual([answer['code'] for answer in answers], ['accepted'] * 6 + ['intake_full'])
        self.assertEqual((answers[-1]['limit'], answers[-1]['sent']), ('total_count', 'nothing_sent'))
        self.assertEqual(self.aggregator.terms()['limits']['reached'], ['total_count'])


class PostingTests(unittest.TestCase):
    """Two aggregators started independently on a chain nobody else touches. The first starts the epoch and posts
    three commitments. Then the blocks from the start of the epoch on are replaced so that the start and that
    posting, the aggregator's own two transactions, lie in one block."""

    @classmethod
    def setUpClass(cls):
        cls.world = world = World(work_window=60)
        cls.addClassCleanup(world.close)
        chain, mine = world.chain, world.mine
        schedule = dict(posting_interval_seconds=3, intake_cutoff_seconds=12, fallback_cutoff_seconds=5)
        cls.first = first = world.aggregator('first', schedule=schedule)
        world.wait_until(lambda: (first.terms()['epoch'] or {}).get('number') == 1)
        cls.list = [worthless(f'posted {index}') for index in range(3)]
        cls.accepted = [submit(first.url, 1, commitment) for commitment in cls.list]
        cls.posted = first.wait_for(lambda step: step['step'] == 'posted')
        cls.status = ask(first.url, 'GET', f'/commitments/1/{cls.list[2]}')
        cls.start_block = chain.epoch(mine, 1)['start_block']
        cls.first_sent = world.sent_by(first.sender)
        cls.posting_receipt = chain.rpc('eth_getTransactionReceipt', [cls.posted['transaction']])
        cls.recorded = leaves_recorded(chain, mine)
        cls.path_holds = chain.call(
            mine, 'commitmentUnderRoot(uint256,bytes32,uint256,bytes32[])',
            ['uint256', 'bytes32', 'uint256', 'bytes32[]'],
            [1, bytes.fromhex(cls.list[2][2:]), cls.status['position'],
             [bytes.fromhex(node[2:]) for node in cls.status['path']]], ['bool'])[0]

        # A second aggregator, started by itself with a key of its own: its first transaction is its posting.
        cls.second = second = world.aggregator('second', schedule=schedule, starts_epochs=False)
        cls.second_list = [worthless(f'second {index}') for index in range(2)]
        for commitment in cls.second_list:
            submit(second.url, 1, commitment)
        cls.second_posted = second.wait_for(lambda step: step['step'] == 'posted')
        cls.second_sent = world.sent_by(second.sender)
        cls.recorded_by_both = leaves_recorded(chain, mine)

        # The blocks are replaced: the first aggregator's start and its posting now lie in one block.
        raw = [chain.rpc('eth_getRawTransactionByHash', [sent['hash']]) for _, sent in cls.first_sent]
        chain.rpc('anvil_reorg', [chain.height() - cls.start_block + 1, [[raw[0], 0], [raw[1], 0]]])
        cls.replayed = [chain.rpc('eth_getTransactionReceipt', [sent['hash']]) for _, sent in cls.first_sent]
        cls.gone = first.wait_for(lambda step: step['step'] == 'posting_gone')
        cls.posted_again = first.wait_for(
            lambda step: step['step'] == 'posted' and step['transaction'] != cls.posted['transaction'])
        cls.again_receipt = chain.rpc('eth_getTransactionReceipt', [cls.posted_again['transaction']])
        cls.start_block_after = chain.epoch(mine, 1)['start_block']
        cls.recorded_after = [entry for entry in leaves_recorded(chain, mine)
                              if entry['transaction'] == cls.posted_again['transaction']]

        cutoff = first.terms()['epoch']['intake_cutoff_at']
        world.wait_until(lambda: world.chain_time() >= cutoff, timeout=90)
        cls.late = submit(first.url, 1, worthless('late'))

    def test_when_a_start_is_due_and_nothing_has_started_the_aggregator_sends_advance_first(self):
        selectors = [called for called, _ in self.first_sent]
        self.assertEqual(selectors, [ADVANCE, RECORD_LEAVES])
        (started,) = self.world.chain.logs(self.world.mine, EPOCH_STARTED)
        self.assertEqual(started['topics'][1], '0x' + (1).to_bytes(32, 'big').hex())

    def test_its_recording_in_a_later_block_fixes_the_waiting_seed_and_records(self):
        receipt = self.posting_receipt
        self.assertEqual(receipt['status'], '0x1')
        self.assertGreater(int(receipt['blockNumber'], 16), self.start_block)
        self.assertEqual([log['topics'][0] for log in receipt['logs']][0], SEED_FIXED)
        self.assertEqual([entry['transaction'] for entry in self.recorded], [self.posted['transaction']])

    def test_the_event_lists_the_commitments_in_the_order_accepted_under_the_root_of_the_padded_tree(self):
        self.assertEqual([answer['code'] for answer in self.accepted], ['accepted'] * 3)
        (entry,) = self.recorded
        self.assertEqual(entry['commitments'], self.list)
        root = reference.leaves_root([bytes.fromhex(commitment[2:]) for commitment in self.list])
        self.assertEqual(entry['root'], '0x' + root.hex())
        self.assertEqual(self.posted['root'], '0x' + root.hex())

    def test_asked_about_a_commitment_it_recorded_it_gives_the_transaction_the_position_and_a_path_that_holds(self):
        status = self.status
        self.assertEqual((status['code'], status['sent']), ('executed', 'sent_known'))
        self.assertEqual((status['transaction'], status['position']), (self.posted['transaction'], 2))
        tree = reference.leaves_tree([bytes.fromhex(commitment[2:]) for commitment in self.list])
        self.assertEqual(status['path'], ['0x' + node.hex() for node in tree.proof(2)[1]])
        self.assertIs(self.path_holds, True)

    def test_a_second_aggregator_started_independently_is_accepted_by_the_mine_with_no_permission_step(self):
        self.assertNotEqual(self.second.sender, self.first.sender)
        # The only transaction it ever sent is the recording itself.
        self.assertEqual([called for called, _ in self.second_sent], [RECORD_LEAVES])
        self.assertEqual(self.second_sent[0][1]['nonce'], '0x0')
        (entry,) = [entry for entry in self.recorded_by_both
                    if entry['transaction'] == self.second_posted['transaction']]
        self.assertEqual(entry['commitments'], self.second_list)
        self.assertEqual(len(self.recorded_by_both), 2)

    def test_a_posting_in_the_block_of_the_start_is_refused_and_the_next_posting_is_recorded(self):
        started, posting = self.replayed
        self.assertEqual(started['status'], '0x1')
        self.assertEqual([log['topics'][0] for log in started['logs']], [EPOCH_STARTED])
        # The same recording, now in the block that starts the epoch: refused, and nothing of it is left.
        self.assertEqual(posting['blockNumber'], started['blockNumber'])
        self.assertEqual((posting['status'], posting['logs']), ('0x0', []))
        self.assertEqual(int(started['blockNumber'], 16), self.start_block_after)
        self.assertEqual(self.gone['transaction'], self.posted['transaction'])
        # The next posting, in a later block, fixes the seed of the epoch as it now stands and records.
        self.assertEqual(self.again_receipt['status'], '0x1')
        self.assertGreater(int(self.again_receipt['blockNumber'], 16), self.start_block_after)
        self.assertEqual(self.again_receipt['logs'][0]['topics'][0], SEED_FIXED)
        (entry,) = self.recorded_after
        self.assertEqual(entry['commitments'], self.list)

    def test_after_the_intake_cutoff_a_commitment_is_refused_with_past_intake_cutoff(self):
        self.assertEqual((self.late['code'], self.late['sent']), ('past_intake_cutoff', 'nothing_sent'))


class ThroughTheAggregatorTests(unittest.TestCase):
    """Two miners commit through one aggregator, which is switched off as soon as it has posted. One names the
    aggregator's payee, the other names somebody else and lists an aggregator that does not answer first. Before
    them an outsider hands in a false commitment made in the first miner's name."""

    NAMED_TIP, OTHER_TIP = 7 * 10 ** 18, 3 * 10 ** 18

    @classmethod
    def setUpClass(cls):
        cls.world = world = World(work_window=40)
        cls.addClassCleanup(world.close)
        chain, mine = world.chain, world.mine
        cls.aggregator = aggregator = world.aggregator(
            schedule=dict(posting_interval_seconds=10, intake_cutoff_seconds=12, fallback_cutoff_seconds=4))
        cls.front = front = world.closing(Front(aggregator.url))
        world.wait_until(lambda: (aggregator.terms()['epoch'] or {}).get('number') == 1)
        cls.terms = aggregator.terms()
        cls.other_payee = address_of('test_perp_aggregator: a payee that is not the aggregator')
        cls.silent = f'http://127.0.0.1:{free_port()}'
        cls.named = named = world.miner('named', [front.url], tip=cls.NAMED_TIP)
        cls.other = other = world.miner('other', [cls.silent, aggregator.url], tip=cls.OTHER_TIP,
                                        payee=cls.other_payee)
        # A false commitment in the first miner's name: a made-up fingerprint for its recipient, whose terms
        # would pay the whole budget to the outsider.
        false = reference.commitment(reference.keccak(b'no work of ' + bytes.fromhex(named.recipient[2:])), BUDGET,
                                     bytes.fromhex(cls.other_payee[2:]))
        cls.false = '0x' + false.hex()
        cls.false_answer = submit(aggregator.url, 1, cls.false, tip=str(BUDGET), payee=cls.other_payee,
                                  source='127.0.0.9')
        results = [miner.wait_for(lambda step: step['step'] == 'result') for miner in (named, other)]
        cls.commitments = [result['commitment'] for result in results]
        world.wait_until(lambda: set(cls.commitments) <= {
            commitment for entry in leaves_recorded(chain, mine) for commitment in entry['commitments']})
        aggregator.close()          # switched off after the posting, long before the commitment deadline
        cls.switched_off_at = world.chain_time()
        cls.statuses = [named.finish(), other.finish()]
        cls.recorded = leaves_recorded(chain, mine)
        cls.epoch = chain.epoch(mine, 1)

    def test_paid_tips_carry_recipient_consent_in_the_proof_and_report_the_loaded_key(self):
        for miner in (self.named, self.other):
            self.assertIs(miner.named('mine')[0]['recipient_key_loaded'], True)
            self.assertEqual(len(self.world.proof_of(miner)[11]), 65)

    def test_both_miners_end_with_their_reward_collected(self):
        self.assertEqual(self.statuses, [0, 0], self.named.text + self.other.text)
        for miner in (self.named, self.other):
            self.assertEqual(self.world.chain.claim(self.world.mine, 1, miner.recipient)[0], 2)

    def test_the_miner_is_verified_through_the_aggregators_recording_and_sends_no_commitment_itself(self):
        # Its own transactions: the proof and the collection, and advance() where the miner's own rule for
        # starting an epoch and fixing a seed had it send one. Nothing that records a commitment.
        sent = [called for called, _ in self.world.sent_by(self.named.sender) if called != ADVANCE]
        self.assertEqual(sent, [PROVE, COLLECT])
        self.assertEqual(self.named.sent('record_commitment'), [])
        proof = self.world.proof_of(self.named)
        (entry,) = [entry for entry in self.recorded if self.commitments[0] in entry['commitments']]
        self.assertEqual(self.world.chain.transaction(entry['transaction'])['from'].lower(),
                         self.aggregator.sender.lower())
        # The proof the mine verified is one under that root.
        self.assertIs(proof[7], True)
        self.assertEqual('0x' + proof[8].hex(), entry['root'])
        self.assertEqual(self.world.chain.call(self.world.mine, 'commitmentRecorded(uint256,bytes32)',
                                               ['uint256', 'bytes32'], [1, bytes.fromhex(self.commitments[0][2:])],
                                               ['bool'])[0], False)

    def test_the_position_and_path_are_rebuilt_from_the_event_with_the_aggregator_switched_off(self):
        (committed,) = self.named.named('committed')
        (entry,) = [entry for entry in self.recorded if self.commitments[0] in entry['commitments']]
        listed = [bytes.fromhex(commitment[2:]) for commitment in entry['commitments']]
        position, path = reference.leaves_tree(listed).proof(entry['commitments'].index(self.commitments[0]))
        self.assertEqual((committed['under_root'], committed['path_from']), (True, 'chain'))
        self.assertEqual((committed['root'], committed['position']), (entry['root'], position))
        self.assertEqual(committed['path'], ['0x' + node.hex() for node in path])
        proof = self.world.proof_of(self.named)
        self.assertEqual((proof[9], list(proof[10])), (position, path))
        # All it ever asked of the aggregator: the terms, and to take the commitment.
        self.assertEqual([(method, path) for method, path, _ in self.front.requests],
                         [('GET', '/terms'), ('POST', '/commitments')])
        # It proved after the deadline, when the aggregator had long been switched off.
        self.assertLess(self.switched_off_at, self.epoch['commit_deadline'])
        self.assertEqual(self.named.named('warning'), [])

    def test_the_aggregator_is_given_the_commitment_and_the_declared_tip_and_payee_and_nothing_else(self):
        (_, _, body), = [request for request in self.front.requests if request[0] == 'POST']
        proof = self.world.proof_of(self.named)
        commitment = self.world.commitment_of(self.named, proof)
        self.assertEqual(json.loads(body), dict(epoch=1, commitment='0x' + commitment.hex(),
                                                tip=str(self.NAMED_TIP), payee=self.aggregator.payee))

    def test_before_it_computes_the_miner_reports_the_aggregator_its_terms_and_the_tip(self):
        steps = [step['step'] for step in self.named.steps]
        self.assertLess(steps.index('relayer'), steps.index('start'))
        (relayer,) = self.named.named('relayer')
        self.assertEqual((relayer['url'], relayer['tip'], relayer['payee']),
                         (self.front.url, str(self.NAMED_TIP), self.aggregator.payee))
        self.assertEqual(relayer['terms']['limits'], self.terms['limits'])
        self.assertEqual(relayer['terms']['statement'], 'the aggregator\'s own statement')
        self.assertIs(relayer['carried'], None)

    def test_the_miner_that_named_the_aggregator_pays_it_the_tip_at_collection(self):
        chain, token = self.world.chain, self.world.token
        reward = BUDGET // 2            # two verified claims share the budget; the remainder is not created
        self.assertEqual(chain.balance_of(token, self.aggregator.payee), self.NAMED_TIP)
        self.assertEqual(chain.balance_of(token, self.named.recipient), reward - self.NAMED_TIP)
        (collected,) = self.named.named('collected')
        self.assertEqual((collected['reward'], collected['tip_paid']), (str(reward), str(self.NAMED_TIP)))

    def test_the_miner_that_named_another_payee_is_still_recorded_and_pays_that_payee(self):
        chain, token = self.world.chain, self.world.token
        self.assertIs(self.terms['named_payee_required'], False)
        listed = {commitment for entry in self.recorded for commitment in entry['commitments']}
        self.assertIn(self.commitments[1], listed)
        self.assertEqual(self.world.proof_of(self.other)[6].lower(), self.other_payee.lower())
        self.assertEqual(chain.balance_of(token, self.other_payee), self.OTHER_TIP)
        self.assertEqual(chain.balance_of(token, self.other.recipient), BUDGET // 2 - self.OTHER_TIP)

    def test_a_miner_whose_first_aggregator_does_not_answer_hands_its_commitment_to_the_next(self):
        delivered = self.other.named('delivered')
        self.assertEqual([(step['url'], step['code']) for step in delivered],
                         [(self.silent, 'unavailable'), (self.aggregator.url, 'accepted')])
        self.assertEqual(self.other.sent('record_commitment'), [])

    def test_a_false_commitment_in_the_miners_name_does_not_keep_its_own_from_being_included_and_proven(self):
        self.assertEqual(self.false_answer['code'], 'accepted')
        listed = [commitment for entry in self.recorded for commitment in entry['commitments']]
        self.assertIn(self.false, listed)
        self.assertIn(self.commitments[0], listed)
        state, tip, paid_to = self.world.chain.claim(self.world.mine, 1, self.named.recipient)
        self.assertEqual((state, tip, paid_to.lower()), (2, self.NAMED_TIP, self.aggregator.payee.lower()))


class FallbackTests(unittest.TestCase):
    """An aggregator that accepts and records nothing, because its sending address holds nothing, and three
    miners in an epoch another party started: one with gas, one without, and one whose aggregator records a
    bare root."""

    CUTOFF = 8

    @classmethod
    def setUpClass(cls):
        cls.world = world = World(work_window=30)
        cls.addClassCleanup(world.close)
        chain, mine = world.chain, world.mine
        chain.advance(mine)
        chain.advance(mine)
        cls.idle = idle = world.aggregator(
            'idle', wei=0, starts_epochs=False,
            schedule=dict(posting_interval_seconds=2, intake_cutoff_seconds=12, fallback_cutoff_seconds=cls.CUTOFF))
        cls.bare = bare = world.closing(BareRootAggregator(chain, mine))
        cls.funded = world.miner('funded', [idle.url], fallback_cutoff_seconds=cls.CUTOFF)
        cls.unfunded = world.miner('unfunded', [idle.url], wei=0, fallback_cutoff_seconds=cls.CUTOFF)
        cls.under_bare_root = world.miner('bare', [bare.url], fallback_cutoff_seconds=cls.CUTOFF)
        cls.statuses = [miner.finish() for miner in (cls.funded, cls.unfunded, cls.under_bare_root)]
        cls.epoch = chain.epoch(mine, 1)

    def test_the_aggregator_accepted_both_commitments_and_recorded_nothing(self):
        for miner in (self.funded, self.unfunded):
            (delivered,) = miner.named('delivered')
            self.assertEqual((delivered['url'], delivered['code']), (self.idle.url, 'accepted'))
        self.assertEqual(leaves_recorded(self.world.chain, self.world.mine), [])
        self.assertEqual(self.world.sent_by(self.idle.sender), [])

    def test_at_the_fallback_cutoff_a_miner_with_gas_records_its_commitment_directly_and_is_still_verified(self):
        miner, chain = self.funded, self.world.chain
        self.assertEqual(self.statuses[0], 0, miner.text)
        sent = [(called, sent) for called, sent in self.world.sent_by(miner.sender) if called != ADVANCE]
        self.assertEqual([called for called, _ in sent], [RECORD_COMMITMENT, PROVE, COLLECT])
        recorded_at = int(chain.block(int(sent[0][1]['blockNumber'], 16))['timestamp'], 16)
        cutoff = self.epoch['commit_deadline'] - self.CUTOFF
        self.assertGreaterEqual(recorded_at, cutoff)
        self.assertLess(recorded_at, self.epoch['commit_deadline'])
        (fallback,) = miner.named('fallback')
        self.assertEqual((fallback['fallback_cutoff_at'], fallback['records_directly']), (cutoff, True))
        (committed,) = miner.named('committed')
        self.assertIs(committed['under_root'], False)
        self.assertEqual(chain.claim(self.world.mine, 1, miner.recipient)[0], 2)
        self.assertEqual(chain.balance_of(self.world.token, miner.recipient), BUDGET // 2)

    def test_a_miner_with_no_gas_reports_that_it_needs_another_relayer_or_gas(self):
        miner = self.unfunded
        self.assertEqual(self.statuses[1], 2, miner.text)
        refusal = miner.steps[-1]
        self.assertEqual((refusal['step'], refusal['code'], refusal['sent']),
                         ('refused', 'commitment_not_recorded', 'nothing_sent'), miner.text)
        self.assertEqual(refusal['needs'], ['another_relayer', 'gas'])
        self.assertEqual(refusal['gas_token'], 'ETH')
        self.assertGreater(int(refusal['gas_token_needed']), 0)
        self.assertEqual(self.world.sent_by(miner.sender), [])
        self.assertEqual(self.world.chain.claim(self.world.mine, 1, miner.recipient)[0], 0)

    def test_for_a_root_recorded_bare_the_miner_warns_that_the_path_exists_only_where_the_aggregator_keeps_it(self):
        miner = self.under_bare_root
        self.assertEqual(self.statuses[2], 0, miner.text)
        (warning,) = miner.named('warning')
        self.assertEqual(warning['code'], 'path_only_at_aggregator')
        self.assertEqual(warning['url'], self.bare.url)
        self.assertIn('only where the aggregator keeps it', warning['detail'])
        (committed,) = miner.named('committed')
        self.assertEqual((committed['under_root'], committed['path_from']), (True, 'aggregator'))
        steps = [step['step'] for step in miner.steps]
        self.assertLess(steps.index('warning'), steps.index('committed'))
        # No event lists its commitment; the path it was served holds against the root the chain shows.
        self.assertEqual(leaves_recorded(self.world.chain, self.world.mine), [])
        proof = self.world.proof_of(miner)
        commitment = self.world.commitment_of(miner, proof)
        self.assertEqual(reference.root_from_path(commitment, proof[9], list(proof[10])), proof[8])
        self.assertEqual(self.world.chain.claim(self.world.mine, 1, miner.recipient)[0], 2)


class LocalOnlyTests(unittest.TestCase):
    def run_program(self, program, *arguments):
        done = subprocess.run([sys.executable, '-B', str(program), *arguments], capture_output=True, text=True)
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        (refusal,) = map(json.loads, done.stdout.splitlines())
        return refusal

    def test_the_aggregator_refuses_a_settings_file_of_a_public_chain_before_the_key_file_is_read(self):
        refusal = self.run_program(
            AGGREGATOR, '--settings', str(ROOT / 'perp_services/chains/hyperevm-testnet.json'), '--mine',
            ZERO_ADDRESS, '--policy', '/nonexistent/policy', '--sending-key-file', '/nonexistent/key', '--port', '0')
        self.assertEqual((refusal['step'], refusal['code'], refusal['sent']),
                         ('refused', 'not_a_local_chain', 'nothing_sent'))

    def test_the_aggregator_does_not_start_without_a_policy_that_states_every_bound(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = write_settings(directory, [(f'http://127.0.0.1:{free_port()}', True)])
            policy = pathlib.Path(directory) / 'policy.json'
            for missing in ('intake', 'schedule', 'named_payee_required', 'payee'):
                stated = {**POLICY, 'payee': ZERO_ADDRESS}
                del stated[missing]
                policy.write_text(json.dumps(stated))
                refusal = self.run_program(AGGREGATOR, '--settings', str(settings), '--mine', ZERO_ADDRESS,
                                           '--policy', str(policy), '--sending-key-file', '/nonexistent/key',
                                           '--port', '0')
                self.assertEqual((refusal['step'], refusal['code'], refusal['field']),
                                 ('refused', 'invalid_field', 'policy'), missing)

    def test_the_miner_speaks_to_no_aggregator_that_is_not_on_this_machine(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = write_settings(directory, [(f'http://127.0.0.1:{free_port()}', True)])
            refusal = self.run_program(
                MINER, '--settings', str(settings), '--mine', ZERO_ADDRESS, '--recipient', ZERO_ADDRESS,
                '--sending-key-file', '/nonexistent/key', '--dir', '/nonexistent/values',
                '--aggregator', 'http://aggregator.invalid:8080')
        self.assertEqual((refusal['step'], refusal['code'], refusal['field'], refusal['sent']),
                         ('refused', 'not_a_local_chain', 'aggregator', 'nothing_sent'))


if __name__ == '__main__':
    unittest.main()
