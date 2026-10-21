"""The reference miner left running over several consecutive short epochs on a local chain (ticket 47).

Through the local-chain script `scripts/perp_miner_keeps_mining.py`: each scene is a disposable Anvil that
produces a block every second, a mine on it with short windows and the test modulus, and the miner program
`perp_miner/keep_mining.py` run as one command. The scenes run at the same time, each on a chain of its own,
before the first test; the tests then read the records. Every expectation is read from the chain by the script
(the miner's transactions as the chain holds them, the mine's events, the epochs' deadlines) or is a number
written here; the miner's own output is used for what only it can say, and is checked against the chain.

The windows of the timing runs are the real configuration scaled down: the work window equals the proof window
(40 seconds for 3,600), the proof margin is a quarter of it (10 for 900), and the miner is paced to need 0.8 or
0.6 of the window.

The modulus is the test modulus, whose factors are public, and every key is made from random bytes for one run.
A passing run authorizes no deployment, signing or use of capital.

    python -B -m unittest discover -s tests -p 'test_perp_miner_keeps_mining.py'      # about seven minutes

`PERP_MINER_SCENES=alone,backlog` runs only the named scenes; the tests of the others are skipped.

The tests at the end run no scene: the miner is made without a chain, with stand-in endpoints, a computing program
whose printed lines the test hands it and a clock the test moves (`PERP_MINER_SCENES=none` runs them alone).
"""
import contextlib
import io
import json
import os
import secrets
import shutil
import subprocess
import tempfile
import time
import types
import unittest
from unittest import mock

from eth_abi import decode
from eth_account import Account

from perp_miner import keep_mining
from perp_services.transaction_sender import NotSent
import worker_state  # noqa: E402  (as keep_mining imports it, from perp_miner/ on the path)
from scripts.perp_miner_keeps_mining import (
    HARDFORK, MARGIN, MINE, MINE_TYPES, PROGRAM, REFUSING_TOKEN, SQUARINGS as SCENE_SQUARINGS, STEADY, TIMING_RUNS,
    WINDOW, PacedComputer, Scene, build_contracts, build_miner, in_epoch, timing, timing_run, together)
from scripts.perp_miner_local_chain import PYTHON, SHORT, LocalChain, Miner, address_of, write_settings

GWEI = 10 ** 9
VOID, COLLECTED = 5, 2
RECORDS = {}
BUILT = {}                          # the mine's creation code and the computing program, built once


def alone(code, computer):
    """Nobody but the miner: it starts every epoch and fixes every seed itself, after a wait of two seconds."""
    with Scene('alone', code, computer, work_window=12, proof_window=12, margin=3, wait=(2, 2), epochs=5) as scene:
        scene.start()
        return scene.finish()


def delayed(code, computer):
    """The pace of a faster machine, except in epoch 3, whose computation the script makes take 0.85 of the window."""
    with Scene('delayed', code, computer, work_window=WINDOW, proof_window=WINDOW, margin=MARGIN,
               wait=(WINDOW, WINDOW), epochs=4, late=0, pace=.6 * WINDOW) as scene:
        scene.paced.set(3, .85 * WINDOW)
        scene.start()
        return scene.finish()


def backlog(code, computer):
    """The token refuses every creation from epoch 3 on; the chain halts for the whole work window of epoch 7,
    which is therefore void, and the token is restored during the halt. A call carries two collections at most."""
    scene = Scene('backlog', code, computer, work_window=10, proof_window=20, margin=2, wait=(30, 30), epochs=8,
                  late=0, options=['--collections-per-call', '2'])
    with scene:
        chain, token = scene.chain, scene.token
        genuine, marks = chain.rpc('eth_getCode', [token, 'latest']), {}

        def after_start(number):
            if number == 7:
                chain.rpc('evm_setIntervalMining', [0])
                chain.place_code(token, genuine)
                marks['restored_at_block'] = chain.height()
                time.sleep(11)
                chain.rpc('evm_setIntervalMining', [1])

        scene.start(after_start)
        scene.wait_until(lambda: chain.latest_epoch(scene.mine) >= 3)
        chain.place_code(token, REFUSING_TOKEN)
        marks['refusing_from_block'] = chain.height()
        return scene.finish() | marks


HIGHEST = 64 * GWEI                 # the user's highest gas price in the two scenes about the gas price


def priced(label, code, computer, epochs, floor, lowered):
    """The gas price is at `floor(first bid)` from the moment the miner first sends its proof for epoch 2; with
    `lowered`, it falls to nothing once that epoch's proof deadline has passed."""
    scene = Scene(label, code, computer, work_window=20, proof_window=20, margin=5, wait=(20, 20), epochs=epochs,
                  late=0, priced=True, options=['--highest-gas-price', str(HIGHEST)])
    with scene:
        chain, raised = scene.chain, {}

        def on_bid(bid):
            if not raised and bid['input'].startswith(MINE):
                if decode(MINE_TYPES, bytes.fromhex(bid['input'][10:]))[1][0] == 2:
                    raised.update(nonce=bid['nonce'], first_bid=bid['gas_price'], floor=floor(bid['gas_price']))
                    scene.endpoint.floor = raised['floor']

        scene.endpoint.on_bid = on_bid
        scene.start()
        if lowered:
            scene.wait_until(lambda: chain.latest_epoch(scene.mine) >= 2 and int(chain.block()['timestamp'], 16)
                             > chain.epoch(scene.mine, 2)['proof_deadline'])
            scene.endpoint.set_floor(0)
        return scene.finish() | dict(raised=raised)


def gas_replaced(code, computer):
    return priced('gas_replaced', code, computer, 4, lambda first: 5 * first, False)


def gas_unpaid(code, computer):
    return priced('gas_unpaid', code, computer, 6, lambda first: 10 * HIGHEST, True)


def seed_replaced(code, computer):
    """The computation of epoch 1 is finished and held back from the miner for eight seconds; meanwhile the script
    replaces the epoch's starting block."""
    with Scene('seed_replaced', code, computer, work_window=20, proof_window=20, margin=5, wait=(0, 0), epochs=1,
               pace=8) as scene:
        miner = scene.start()
        seed = miner.wait_for(lambda step: step['step'] == 'seed')
        scene.wait_until(scene.paced.finished)
        scene.chain.replace_blocks_from(seed['start_block'])
        replaced_at = time.time()
        old = scene.paced.finished()[0][2]
        record = scene.finish()
        return record | dict(old_seed=seed, old_result=old, replaced_at=replaced_at,
                             old_file_exists=os.path.exists(old['saved_values_file']))


def small_block(code, computer):
    """The settings file says a block holds 1,000,000 gas: a proof and a commitment do not fit one call."""
    with Scene('small_block', code, computer, work_window=12, proof_window=12, margin=3, wait=(12, 12), epochs=3,
               late=0, block_gas_limit=1_000_000) as scene:
        scene.start()
        return scene.finish()


def restarted(code, computer):
    """Nobody but the miner, as in `alone`, and the miner is stopped twice: by `stop` once its commitment for
    epoch 1 is recorded, and by SIGKILL once the proof of epoch 2 is released and before it is sent, when the
    work window of epoch 2 has closed. Each time it is started again with the same key and directory."""
    with Scene('restarted', code, computer, work_window=12, proof_window=12, margin=3, wait=(2, 2),
               epochs=4) as scene:
        miner = scene.start()
        miner.wait_for(lambda step: step['step'] == 'committed' and step['epoch'] == 1)
        stopping = control('stop', miner.values)
        miner.restart(graceful=True)
        miner.wait_for(lambda step: step['step'] == 'released' and step['epoch'] == 2)
        killed_at = int(scene.chain.block()['timestamp'], 16)
        miner.restart()
        return scene.finish() | dict(stopping=stopping, killed_at=killed_at, restarts=miner.restarts,
                                     status=control('status', miner.values))


SCENES = dict(alone=alone, restarted=restarted, delayed=delayed, backlog=backlog, gas_replaced=gas_replaced, gas_unpaid=gas_unpaid,
              seed_replaced=seed_replaced, small_block=small_block,
              **{name: (lambda code, computer, name=name, run=run: timing_run(name, code, computer, **run))
                 for name, run in TIMING_RUNS.items()})


def setUpModule():
    """Compiles the contracts, builds the computing program and runs every scene, all at the same time."""
    build = tempfile.mkdtemp(prefix='perp-miner-keeps-build-')
    unittest.addModuleCleanup(shutil.rmtree, build, ignore_errors=True)
    code, computer = build_contracts(), build_miner(build)
    BUILT.update(code=code, computer=computer)
    wanted = os.environ.get('PERP_MINER_SCENES')
    scenes = {name: scene for name, scene in SCENES.items() if wanted is None or name in wanted.split(',')}
    RECORDS.update(together({name: (lambda scene=scene: scene(code, computer)) for name, scene in scenes.items()}))


class SceneCase(unittest.TestCase):
    scene = None

    def setUp(self):
        if self.scene not in RECORDS:
            self.skipTest(f'the scene {self.scene} was not run')
        self.record = RECORDS[self.scene]
        if isinstance(self.record, BaseException):
            raise self.record
        self.epochs, self.sent = self.record['epochs'], self.record['transactions']

    def steps(self, name, **fields):
        return [step for step in self.record['steps'] if step['step'] == name
                and all(step.get(field) == value for field, value in fields.items())]

    def assert_done(self):
        self.assertEqual(self.record['exit_status'], 0, self.record['text'])
        self.assertEqual(self.record['steps'][-1]['step'], 'done', self.record['text'])

    def carrying_proof(self, number):
        """The one transaction of the miner in which the mine verified its claim for epoch `number`."""
        (sent,) = [sent for sent in self.sent if number in sent['verified']]
        return sent


class AloneTests(SceneCase):
    """Five consecutive epochs by the miner's own transactions and nobody else's."""
    scene = 'alone'

    def test_the_recipient_is_verified_in_each_of_five_consecutive_epochs_and_has_collected_them_all(self):
        self.assert_done()
        self.assertEqual(sorted(self.epochs), [1, 2, 3, 4, 5, 6])      # the sixth was started by the last proof
        for number in range(1, 6):
            self.assertEqual((self.epochs[number]['count'], self.epochs[number]['claim']), (1, COLLECTED), number)
            proving = self.carrying_proof(number)
            self.assertLess(proving['timestamp'], self.epochs[number]['proof_deadline'])
        self.assertEqual(self.epochs[6]['claim'], 0)
        self.assertEqual(self.record['balance'], 5_000_000_000_000_000_000_005)
        self.assertEqual(sorted(number for sent in self.sent for number in sent['collected']), [1, 2, 3, 4, 5])

    def test_the_miner_starts_the_next_epoch_with_mine_carrying_its_ready_proof_and_never_a_single_prove(self):
        for number in range(2, 7):
            (starting,) = [sent for sent in self.sent if number in sent['started']]
            self.assertEqual((starting['call'], starting['proof_epoch'], starting['verified']),
                             ('mine', number - 1, [number - 1]), number)
        self.assertEqual({sent['call'] for sent in self.sent}, {'advance', 'mine', 'record_commitment'})

    def test_nothing_printed_and_nothing_sent_before_a_commitment_deadline_holds_that_epochs_result(self):
        for number in range(1, 6):
            proving = self.carrying_proof(number)
            self.assertEqual((len(proving['result']), len(proving['proof_value'])), (512, 512))
            for withheld in (proving['result'], proving['proof_value']):
                self.assertNotIn(withheld[:32], self.record['text'])
                self.assertNotIn(withheld[-32:], self.record['text'])
                carrying = [at for at, raw in self.record['raw_transactions'] if withheld in raw]
                self.assertGreaterEqual(len(carrying), 1)
                self.assertGreaterEqual(min(carrying), self.epochs[number]['commit_deadline'])

    def test_collections_ride_with_a_proof_while_one_is_coming_and_go_alone_at_the_end(self):
        riding = [(sent['proof_epoch'], sent['collections']) for sent in self.sent if sent['collections']]
        self.assertEqual(riding, [(2, [1]), (3, [2]), (4, [3]), (5, [4]), (None, [5])])


class RestartedTests(SceneCase):
    """Four epochs by a miner that was stopped once and killed once in the middle of them."""
    scene = 'restarted'

    def runs(self):
        bounds = [0, *self.record['restarts'], len(self.record['steps'])]
        return [self.record['steps'][start:end] for start, end in zip(bounds, bounds[1:])]

    def test_every_committed_epoch_is_proved_once_and_collected_and_the_last_run_ends_done(self):
        self.assert_done()
        committed = sorted({number for sent in self.sent for number in sent['committed']})
        self.assertEqual(committed, [1, 2, 3, 4])
        for number in committed:
            self.assertEqual((self.epochs[number]['count'], self.epochs[number]['claim']), (1, COLLECTED), number)
            self.assertLess(self.carrying_proof(number)['timestamp'], self.epochs[number]['proof_deadline'])
        self.assertEqual(sorted(number for sent in self.sent for number in sent['collected']), [1, 2, 3, 4])
        self.assertEqual(self.record['balance'], 4_000_000_000_000_000_000_004)

    def test_the_stop_ended_the_first_run_and_each_later_run_took_up_the_committed_epoch(self):
        first, second, third = self.runs()
        status, stopping = self.record['stopping']
        self.assertEqual((status, stopping['stopped'], first[-1]['step']), (0, True, 'stopped'))
        self.assertEqual([(step['epoch'], step['phase']) for step in second if step['step'] == 'resumed'],
                         [(1, 'committed')])
        self.assertEqual([(step['epoch'], step['phase']) for step in third if step['step'] == 'resumed'],
                         [(2, 'committed')])
        # Epoch 2 was killed after its work window closed: only the saved state could take it up.
        self.assertGreaterEqual(self.record['killed_at'], self.epochs[2]['commit_deadline'])
        self.assertTrue(any(step['step'] == 'proved' and step['epoch'] == 2 for step in third))

    def test_status_after_the_run_reports_the_totals_the_chain_shows(self):
        status, said = self.record['status']
        self.assertEqual((status, said['running'], said['finished'], said['outstanding']), (0, False, True, []))
        self.assertEqual((said['totals']['proved'], said['totals']['collected']), (4, 4))
        self.assertEqual(said['totals']['reward_collected'], str(self.record['balance']))


class TimingCase(SceneCase):
    """One of the three timing runs: epochs 3 to 7 are the steady state, five consecutive epochs."""
    share, late, shared = None, None, None

    def setUp(self):
        super().setUp()
        self.rows = [timing(self.record, number) for number in STEADY]

    def test_the_windows_the_pace_and_the_margin_are_in_the_proportions_of_the_real_configuration(self):
        self.assertEqual(list(STEADY), [3, 4, 5, 6, 7])
        # 3,600 : 3,600 : 2,880 or 2,160 : 900 seconds, divided by 90.
        self.assertEqual((self.record['work_window'], self.record['proof_window'], self.record['margin']),
                         (40, 40, 10))
        self.assertEqual(self.record['pace'], {.8: 32, .6: 24}[self.share])
        for epoch in self.epochs.values():
            self.assertEqual((epoch['commit_deadline'] - epoch['start'],
                              epoch['proof_deadline'] - epoch['commit_deadline']), (40, 40))

    def test_the_recipient_is_verified_in_every_epoch_and_has_collected_every_final_epoch_by_the_end(self):
        self.assert_done()
        for number in range(1, 8):
            self.assertEqual((self.epochs[number]['count'], self.epochs[number]['claim']), (1, COLLECTED), number)
            self.assertLess(self.carrying_proof(number)['timestamp'], self.epochs[number]['proof_deadline'])
        self.assertEqual(self.record['balance'], 7_000_000_000_000_000_000_007)

    def test_the_condition_for_a_shared_call_held_or_not_as_the_arithmetic_says(self):
        for row in self.rows:
            print(f'{self.scene}: epoch {row["epoch"]}: c = {row["c"]}, m = {row["m"]}, P = {row["P"]}, '
                  f'd = {row["d"]}, c + m <= P - d: {row["held"]}; {len(row["transactions"])} transaction(s)')
            self.assertEqual((row['m'], row['P'], row['d']), (10, 40, self.late), row)
            # The computation takes its share of the window from the moment the seed is known.
            self.assertGreaterEqual(row['c'], self.share * 40, row)
            self.assertLess(row['c'], self.share * 40 + 4, row)
            self.assertIs(row['held'], self.shared, row)
            # The miner's own statement, made when it sent the proof, agrees.
            self.assertEqual((row['miner']['m'], row['miner']['P'], row['miner']['d'], row['miner']['shares_a_call']),
                             (10, 40, self.late, self.shared), row)

    def test_the_number_of_transactions_in_each_steady_epoch(self):
        counts = [len(in_epoch(self.record, number)) for number in STEADY]
        print(f'{self.scene}: transactions of the miner in epochs 3 to 7: {counts}')
        self.assertEqual(counts, [1 if self.shared else 2] * 5)

    def carried(self, number):
        return [(sent['call'], sent['collections'], sent['proof_epoch'], sent['commitment_epoch'],
                 sent['collected'], sent['verified'], sent['committed']) for sent in in_epoch(self.record, number)]


class TwoTransactions(TimingCase):
    shared = False

    def test_each_steady_epoch_has_the_proof_with_its_collections_and_then_the_commitment(self):
        for n in STEADY:
            self.assertEqual(self.carried(n), [('mine', [n - 2], n - 1, None, [n - 2], [n - 1], []),
                                               ('record_commitment', [], None, n, [], [], [n])])

    def test_the_proof_is_sent_as_soon_as_it_is_built_and_is_not_held_for_a_shared_call(self):
        # A miner that held the proof would send it when the margin is reached, 30 seconds less the lateness
        # after the start, or with the commitment, later still.
        for row in self.rows:
            proving, committing = row['transactions']
            self.assertLessEqual(proving['seconds_after_start'], 5, row)
            self.assertGreaterEqual(committing['seconds_after_start'], 24, row)
            self.assertEqual((row['miner']['sent'], row['miner']['reason']), ('proof_first', 'no_shared_call'))


class ReferenceSpeedTests(TwoTransactions):
    """Paced to need 0.8 of the window, every epoch started at the previous deadline: 32 + 10 > 40."""
    scene, share, late = 'reference', .8, 0


class FasterStartedLateTests(TwoTransactions):
    """Paced to need 0.6 of the window, every epoch started late by a fifth of it: 24 + 10 > 40 - 8."""
    scene, share, late = 'faster_started_late', .6, 8


class FasterTests(TimingCase):
    """Paced to need 0.6 of the window, every epoch started at the previous deadline: 24 + 10 <= 40."""
    scene, share, late, shared = 'faster', .6, 0, True

    def test_each_steady_epoch_has_one_call_that_collects_proves_and_commits(self):
        for n in STEADY:
            self.assertEqual(self.carried(n), [('mine', [n - 2], n - 1, n, [n - 2], [n - 1], [n])])
            self.assertEqual(self.rows[n - 3]['miner']['sent'], 'with_commitment')

    def test_the_shared_call_is_included_before_the_margin_is_reached(self):
        for row in self.rows:
            self.assertLess(row['transactions'][0]['seconds_after_start'], 30, row)


class DelayedTests(SceneCase):
    """The margin is reached before the result of epoch 3 is ready."""
    scene = 'delayed'

    def test_the_proof_is_sent_alone_when_the_margin_is_reached_and_is_verified(self):
        self.assert_done()
        start = self.epochs[3]['start']
        self.assertEqual((start - self.epochs[2]['commit_deadline'], self.epochs[2]['proof_deadline'] - start),
                         (0, 40))
        proving = self.carrying_proof(2)
        self.assertEqual((proving['call'], proving['proof_epoch'], proving['commitment_epoch'], proving['committed']),
                         ('mine', 2, None, []))
        # The margin is reached 30 seconds after the start of epoch 3; the result is ready after 34 at the least.
        self.assertGreaterEqual(proving['timestamp'] - start, 29)
        self.assertLessEqual(proving['timestamp'] - start, 33)
        (committing,) = [sent for sent in self.sent if 3 in sent['committed']]
        self.assertEqual(committing['call'], 'record_commitment')
        self.assertGreaterEqual(committing['timestamp'] - start, 34)
        self.assertLess(proving['block'], committing['block'])
        (said,) = self.steps('timing', proof_epoch=2)
        self.assertEqual((said['reason'], said['sent'], said['shares_a_call']), ('margin_reached', 'proof_first', True))
        self.assertEqual(len(self.steps('holding', epoch=2, held_for='shared_call')), 1)

    def test_before_the_delay_the_same_miner_shared_one_call(self):
        (sent,) = in_epoch(self.record, 2)
        self.assertEqual((sent['call'], sent['proof_epoch'], sent['commitment_epoch'], sent['verified'],
                          sent['committed']), ('mine', 1, 2, [1], [2]))

    def test_every_epoch_is_verified_and_collected(self):
        self.assertEqual([self.epochs[number]['claim'] for number in range(1, 5)], [COLLECTED] * 4)


class BacklogTests(SceneCase):
    """One epoch void and collections that failed: the older reward first, then the rest, two a call."""
    scene = 'backlog'

    def test_the_script_made_one_epoch_void_and_collections_fail(self):
        self.assert_done()
        self.assertEqual((self.epochs[7]['state'], self.epochs[7]['count'], self.epochs[7]['claim']), (VOID, 0, 0))
        failed = [sent for sent in self.sent if sent['collection_skipped']]
        self.assertGreaterEqual(len(failed), 1)
        self.assertIn(1, failed[0]['collection_skipped'])
        for sent in failed:
            self.assertGreaterEqual(sent['block'], self.record['refusing_from_block'])
            self.assertLessEqual(sent['block'], self.record['restored_at_block'])
            self.assertEqual(sent['collected'], [])
            # A collection that fails undoes neither the proof nor the commitment sent with it.
            self.assertEqual((sent['verified'], sent['committed']), ([sent['proof_epoch']], [sent['commitment_epoch']]))
        self.assertGreaterEqual(len(self.steps('collection_skipped', epoch=1)), 1)

    def test_the_older_outstanding_reward_is_collected_first_and_then_the_rest(self):
        collected = [number for sent in self.sent for number in sent['collected']]
        self.assertEqual(collected, [1, 2, 3, 4, 5, 6, 8, 9])
        self.assertEqual([self.epochs[number]['claim'] for number in (1, 2, 3, 4, 5, 6, 8, 9)], [COLLECTED] * 8)
        self.assertEqual(self.record['balance'], 8_000_000_000_000_000_000_008)

    def test_a_call_carries_no_more_than_the_bound_and_always_the_oldest_that_are_due(self):
        self.assertLessEqual(max(len(sent['collections']) for sent in self.sent), 2)
        outstanding, full = set(), 0
        for sent in self.sent:
            # What the chain shows as due when the call was included: verified before it, not collected, final.
            due = sorted(number for number in outstanding if self.epochs[number]['proof_deadline'] <= sent['timestamp'])
            if sent['collections']:
                self.assertEqual(sent['collections'], due[:len(sent['collections'])], sent)
                full += len(due) > 2
            outstanding |= set(sent['verified'])
            outstanding -= set(sent['collected'])
        self.assertEqual(outstanding, set())
        self.assertGreaterEqual(full, 1)        # at least once more were due than one call carries

    def test_after_the_void_epoch_the_proof_and_the_collections_are_for_older_epochs(self):
        proving = self.carrying_proof(6)
        self.assertGreaterEqual(proving['timestamp'], self.epochs[7]['commit_deadline'])
        self.assertEqual(proving['collections'], [1, 2])
        self.assertEqual(proving['collected'], [1, 2])
        self.assertEqual([sent for sent in self.sent if 7 in sent['collections'] or sent['proof_epoch'] == 7
                          or sent['commitment_epoch'] == 7], [])


class GasCase(SceneCase):
    def setUp(self):
        super().setUp()
        raised = self.record['raised']
        self.floor, self.first = raised['floor'], raised['first_bid']
        self.bids = [bid for bid in self.record['bids'] if bid['nonce'] == raised['nonce']]
        (self.submitted,) = [step for step in self.steps('submitted') if step['nonce'] == raised['nonce']]
        self.deadline = self.epochs[2]['proof_deadline']

    def assert_on_the_schedule(self, bids):
        """Each replacement bids a constant factor more, a tenth at the least, at evenly spaced moments that
        reach the highest price before the proof deadline less the margin."""
        prices, moments = [bid['gas_price'] for bid in bids], [bid['at'] for bid in bids]
        self.assertEqual((prices[0], self.submitted['gas_price']), (self.first, str(self.first)))
        self.assertEqual((self.submitted['highest_gas_price'], self.submitted['replacements_planned']),
                         (str(HIGHEST), 6))
        factor = (HIGHEST / self.first) ** (1 / 6)
        self.assertGreater(factor, 1.1)
        reach, sent_at = self.submitted['reach_highest_at'], moments[0]
        self.assertLessEqual(reach, self.deadline - 5)
        for index in range(1, len(bids)):
            self.assertAlmostEqual(prices[index] / prices[index - 1], factor, delta=.001)
            self.assertAlmostEqual(moments[index], sent_at + index * (reach - sent_at) / 6, delta=.6)


class GasReplacedTests(GasCase):
    """The gas price is five times the miner's first bid and below the user's highest."""
    scene = 'gas_replaced'

    def test_the_pending_transaction_is_replaced_on_the_schedule_and_lands_before_the_deadline(self):
        self.assert_done()
        self.assertEqual(self.floor, 5 * self.first)
        self.assertLess(self.floor, HIGHEST)
        self.assertGreaterEqual(len(self.bids), 2)
        self.assert_on_the_schedule(self.bids)
        # Every bid below the gas price stayed pending; the first one at or above it was included.
        self.assertEqual([bid['gas_price'] >= self.floor for bid in self.bids], [False] * (len(self.bids) - 1) + [True])
        landed = self.carrying_proof(2)
        self.assertEqual((landed['hash'], landed['gas_price'], landed['nonce']),
                         (self.bids[-1]['hash'], self.bids[-1]['gas_price'], self.bids[-1]['nonce']))
        self.assertLess(landed['gas_price'], HIGHEST)
        self.assertLess(landed['timestamp'], self.deadline)
        self.assertEqual(len(self.steps('replaced', nonce=landed['nonce'])), len(self.bids) - 1)

    def test_every_epoch_is_verified_and_collected(self):
        self.assertEqual([self.epochs[number]['claim'] for number in range(1, 5)], [COLLECTED] * 4)


class GasUnpaidTests(GasCase):
    """The gas price is ten times the user's highest until the proof deadline of epoch 2 has passed."""
    scene = 'gas_unpaid'

    def test_the_bids_reach_the_users_highest_price_before_the_deadline_and_go_no_higher(self):
        self.assertEqual(self.floor, 640 * GWEI)
        self.assertEqual(len(self.bids), 7)
        self.assert_on_the_schedule(self.bids)
        self.assertEqual(self.bids[-1]['gas_price'], HIGHEST)
        self.assertLess(self.bids[-1]['at'], self.deadline - 5 + .6)
        self.assertEqual(max(bid['gas_price'] for bid in self.record['bids']), HIGHEST)

    def test_the_proof_is_reported_as_unpaid_work_with_the_reason(self):
        (unpaid,) = self.steps('unpaid_work')
        self.assertEqual((unpaid['epoch'], unpaid['what'], unpaid['code'], unpaid['highest_gas_price'],
                          unpaid['last_gas_price'], unpaid['proof_deadline']),
                         (2, 'proof', 'gas_price_above_highest', str(HIGHEST), str(HIGHEST), self.deadline))
        self.assertGreater(int(unpaid['gas_price_seen']), HIGHEST)
        self.assertEqual(unpaid['transactions'], [bid['hash'] for bid in self.bids])
        self.assertGreaterEqual(unpaid['at'], self.deadline)
        self.assertEqual((self.epochs[2]['claim'], self.epochs[2]['count']), (0, 0))
        self.assertEqual([sent for sent in self.sent if 2 in sent['verified']], [])

    def test_the_miner_continues_with_the_next_epoch(self):
        self.assert_done()
        # The commitment for epoch 3 was in the same pending call; epochs 4 to 6 are mined after it.
        self.assertEqual([self.epochs[number]['claim'] for number in range(1, 7)],
                         [COLLECTED, 0, 0, COLLECTED, COLLECTED, COLLECTED])
        (missed,) = self.steps('not_committed')
        self.assertEqual((missed['epoch'], missed['code']), (3, 'gas_price_above_highest'))
        self.assertEqual(self.record['balance'], 4_000_000_000_000_000_000_004)


class SeedReplacedTests(SceneCase):
    """A replaced block changes the seed between computing and committing."""
    scene = 'seed_replaced'

    def test_the_block_was_replaced_after_the_computation_and_before_any_commitment_was_sent(self):
        (epoch, printed_at, _), again = self.record['computed'][0], self.record['computed'][1:]
        self.assertEqual((epoch, [entry[0] for entry in again]), (1, [1]))
        self.assertLess(printed_at, self.record['replaced_at'])
        self.assertEqual([step for step in self.steps('submitted') if step['action'] != 'advance'
                          and step['at'] < self.record['replaced_at']], [])

    def test_the_miner_discards_the_saved_values_of_the_old_seed(self):
        (changed,) = self.steps('seed_changed')
        old = self.record['old_seed']
        self.assertEqual((changed['epoch'], changed['old_seed'], changed['old_start_block_hash']),
                         (1, old['seed'], old['start_block_hash']))
        self.assertEqual(changed['discarded_saved_values_file'], self.record['old_result']['saved_values_file'])
        self.assertIs(self.record['old_file_exists'], False)

    def test_the_miner_does_not_commit_to_the_old_seed(self):
        self.assert_done()
        old = self.record['old_result']['commitment']
        self.assertEqual(len(old), 66)
        self.assertGreater(len(self.record['raw_transactions']), 4)
        self.assertEqual([raw for _, raw in self.record['raw_transactions'] if old[2:] in raw], [])
        (committing,) = [sent for sent in self.sent if sent['commitment_epoch'] is not None]
        (committed,) = self.steps('committed')
        self.assertEqual((committing['commitment_epoch'], committing['commitment'], committing['committed']),
                         (1, committed['commitment'], [1]))
        self.assertNotEqual(committed['commitment'], old)
        self.assertNotEqual(self.steps('seed')[-1]['seed'], self.record['old_seed']['seed'])
        self.assertEqual((self.epochs[1]['claim'], self.record['balance']), (COLLECTED, 1_000_000_000_000_000_000_001))


class SmallBlockTests(SceneCase):
    """A proof and a commitment that would not fit a block of 1,000,000 gas."""
    scene = 'small_block'

    def test_the_proof_is_sent_without_the_commitment_which_follows_by_itself(self):
        self.assert_done()
        for number in (2, 3):
            proving, committing = in_epoch(self.record, number)
            self.assertEqual((proving['call'], proving['proof_epoch'], proving['commitment_epoch'], proving['verified']),
                             ('mine', number - 1, None, [number - 1]))
            self.assertEqual((committing['call'], committing['committed']), ('record_commitment', [number]))
        self.assertLessEqual(max(sent['gas'] for sent in self.sent), 1_000_000)
        said = self.steps('does_not_fit')
        self.assertEqual([(step['proof_epoch'], step['commitment_epoch'], step['block_gas_limit']) for step in said],
                         [(1, 2, 1_000_000), (2, 3, 1_000_000)])
        self.assertEqual([self.epochs[number]['claim'] for number in (1, 2, 3)], [COLLECTED] * 3)


SQUARINGS = 2 ** 20                 # T of the stand-in miner below
SEED = '0x' + '01' * 32


def printed(call):
    """What `call` returns, and the steps it printed."""
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        value = call()
    return value, [json.loads(line) for line in out.getvalue().splitlines()]


class StandInRuntime:
    """The checked-runtime seam of `Mining`: every endpoint is the test's stand-in, and nothing is verified."""

    def __init__(self, endpoint):
        self.endpoint = endpoint

    def verify(self, *, settings, mine):
        pass

    def transport(self, url, guard=None):
        return self.endpoint


class StandIn(unittest.TestCase):
    """The miner left running with what its constructor would have read: no chain, an endpoint that answers
    here, a clock the test moves, and a directory of saved values of its own."""

    gas_price = GWEI

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix='perp-miner-keeps-standin-')
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)
        self.now, self.handed = 1_000_000.0, []
        settings = write_settings(self.dir, [('http://127.0.0.1:1', True)], proof_margin=10)
        key_file = os.path.join(self.dir, 'sending-key')
        with open(key_file, 'w') as file:
            file.write('0x' + secrets.token_bytes(32).hex())
        os.chmod(key_file, 0o600)
        args = keep_mining.parser().parse_args([
            '--settings', str(settings), '--mine', '0x' + '11' * 20, '--recipient', '0x' + '33' * 20,
            '--sending-key-file', key_file, '--dir', self.dir, '--computer', 'perp-miner'])
        # The real worker, built through the seam an installed package uses: its endpoints are this stand-in.
        mining = self.mining = keep_mining.Mining(args, checked_runtime=StandInRuntime(self.endpoint))
        mining.clock = lambda: self.now
        mining.fixed = dict(squarings=SQUARINGS)
        mining.identity = lambda number: dict(start_block=number, start_block_hash='0x00', seed=SEED)
        mining.statement = lambda number, seed: []

    def endpoint(self, method, params):
        if method == 'eth_chainId':
            return hex(31337)
        if method == 'eth_getBlockByNumber':
            return dict(number='0x10', timestamp='0x1000', hash='0x' + '10' * 32, parentHash='0x' + '0f' * 32)
        if method == 'eth_estimateGas':
            return hex(100_000)
        if method == 'eth_gasPrice':
            return hex(self.gas_price)
        if method == 'eth_getTransactionCount':
            return hex(0)
        if method == 'eth_sendRawTransaction':
            self.handed.append(params[0])
            return '0x' + '77' * 32
        raise AssertionError(method)

    def latest(self, number, window=40):
        start = int(self.now)
        return dict(number=number, state=keep_mining.WORK_WINDOW, seed=SEED, start=start,
                    commit_deadline=start + window, proof_deadline=start + 2 * window)

    def job(self, number, window=40):
        job = self.mining.jobs[number] = keep_mining.Job(number, self.mining.identity(number),
                                                          self.latest(number, window))
        job.process = mock.Mock()
        job.process.poll.return_value = None    # still computing until the test hands over its `result`
        return job

    def values(self, h):
        path = os.path.join(self.dir, f'{h[2:]}-spacing-2400.values')
        with open(path, 'wb') as file:
            file.write(b'saved')
        return path

    def begun(self, job, h='0x' + 'ab' * 32):
        """The computing program of `job` has printed its first steps, and has saved values."""
        path = self.values(h)
        for step in (dict(step='start', spacing=2400), dict(step='base', h=h, g='0x02')):
            job.lines.put(json.dumps(step))
        printed(lambda: self.mining.drain(job))
        return path

    def computed(self, job, squarings, compute_seconds, seconds):
        """The computing program of `job` hands over its `result` `seconds` after it was started, having
        computed `squarings` squarings in `compute_seconds` of them."""
        job.launched_at = self.now
        path = self.begun(job)
        self.now += seconds
        job.lines.put(json.dumps(dict(step='result', commitment='0x' + 'cd' * 32, squarings_this_run=squarings,
                                      compute_seconds=compute_seconds, saved_values=1, disk_bytes=1,
                                      saved_values_file=path)))
        printed(lambda: self.mining.drain(job))
        return path

    def work(self, latest):
        with mock.patch.object(keep_mining.subprocess, 'Popen') as started:
            started.return_value.stdout = []
            return printed(lambda: self.mining.work(latest))[1]


class MeasuredSpeedTests(StandIn):
    """Review finding 5: the speed is measured on a computation, not on a run that resumed near its end."""

    def test_the_speed_is_the_computing_time_the_program_reports_for_a_whole_computation(self):
        self.computed(self.job(1), SQUARINGS, 10.48576, seconds=12.5)
        self.assertAlmostEqual(self.mining.seconds_per_squaring, 10.48576 / SQUARINGS)

    def test_a_run_resumed_near_the_end_of_its_computation_leaves_the_measured_speed_as_it_was(self):
        self.computed(self.job(1), SQUARINGS, 10.48576, seconds=12.5)
        measured = self.mining.seconds_per_squaring
        # Restarted: the run computes the 736 squarings left, after starting, computing the base and checking
        # the saved values, and its result is taken up to a poll later.
        self.computed(self.job(2), 736, 0.007, seconds=3.0)
        self.assertEqual(self.mining.seconds_per_squaring, measured)

    def test_after_a_restart_near_the_end_of_a_computation_the_next_epoch_is_still_computed(self):
        self.computed(self.job(1), 736, 0.007, seconds=3.0)
        self.now += 10
        steps = self.work(self.latest(2, window=40))
        self.assertEqual([step['step'] for step in steps], ['seed'])
        self.assertEqual((self.mining.taken, self.mining.jobs[2].dead), (1, False))


class ForgottenValuesTests(StandIn):
    """Review finding 6: the saved values of an epoch that can no longer be proved are deleted."""

    def test_a_computation_abandoned_when_the_next_epoch_starts_leaves_no_saved_values(self):
        kept = self.values('0x' + 'ef' * 32)
        abandoned = self.job(1)
        path = self.begun(abandoned)
        steps = self.work(self.latest(2))
        self.assertEqual([step['step'] for step in steps], ['abandoned', 'seed'])
        self.assertTrue(abandoned.dead)
        self.assertFalse(os.path.exists(path))
        self.assertTrue(os.path.exists(kept))

    def refusing(self, refusal):
        """`submit` sends nothing, as it does when the gas estimate, price or nonce read raises `refusal`."""
        def submit(*arguments, **said):
            self.mining.not_sent = refusal
            return None
        self.mining.submit = submit

    def test_a_commitment_that_could_not_be_sent_in_any_attempt_leaves_no_saved_values(self):
        job = self.job(1)
        path = self.computed(job, SQUARINGS, 1.0, seconds=1.0)
        self.refusing(NotSent('refused_in_simulation', 'the mine refuses', simulated=True, reason='0x12345678'))
        for attempt in range(1, keep_mining.ATTEMPTS):
            printed(lambda: self.mining.send_commitment(job))
            self.assertEqual((job.dead, os.path.exists(path)), (False, True), attempt)
        _, steps = printed(lambda: self.mining.send_commitment(job))
        self.assertEqual(steps[-1]['step'], 'not_committed')
        self.assertTrue(job.dead)
        self.assertFalse(os.path.exists(path))

    def test_an_endpoint_that_does_not_answer_never_costs_a_commitment_attempt(self):
        """Review finding P1 (2026-10-21): a rate-limited or unreachable endpoint is not a refusal by the mine. The
        computed result is kept and the commitment is tried again on the next loop, however long the outage."""
        job = self.job(1)
        path = self.computed(job, SQUARINGS, 1.0, seconds=1.0)
        self.refusing(NotSent('unavailable', 'HTTP Error 429: Too Many Requests'))
        for attempt in range(keep_mining.ATTEMPTS * 3):
            printed(lambda: self.mining.send_commitment(job))
            self.assertEqual((job.dead, job.commit_tries, os.path.exists(path)), (False, 0, True), attempt)
        # Once the endpoint answers and the mine refuses in simulation, the attempts count again.
        self.refusing(NotSent('refused_in_simulation', 'the mine refuses', simulated=True, reason='0x12345678'))
        printed(lambda: self.mining.send_commitment(job))
        self.assertEqual(job.commit_tries, 1)

    def test_a_commitment_the_mine_did_not_record_after_every_attempt_leaves_no_saved_values(self):
        job = self.job(1)
        path = self.computed(job, SQUARINGS, 1.0, seconds=1.0)
        self.mining.read_from = lambda block, calls: [(False,)]
        job.commit_tries = keep_mining.ATTEMPTS - 1
        printed(lambda: self.mining.after_commitment(job, 30))
        self.assertEqual((job.dead, os.path.exists(path)), (False, True))
        job.commit_tries = keep_mining.ATTEMPTS
        _, steps = printed(lambda: self.mining.after_commitment(job, 31))
        self.assertEqual((steps[-1]['step'], steps[-1]['code']), ('not_committed', 'commitment_missing'))
        self.assertTrue(job.dead)
        self.assertFalse(os.path.exists(path))


class NoGasPriceTests(StandIn):
    """An endpoint that reports a gas price of nothing."""

    gas_price = 0

    def test_there_is_no_replacement_schedule_from_a_first_bid_of_nothing(self):
        for highest in (0, HIGHEST):
            self.assertEqual(keep_mining.replacement_schedule(0, highest, 0, 60, 10, 6), [])

    def test_a_transaction_bid_at_nothing_is_sent_and_held_as_pending(self):
        pending, steps = printed(lambda: self.mining.submit('advance', b'\x01', 100_000, dict(start=3),
                                                            self.now + 10))
        self.assertEqual(len(self.handed), 1)
        self.assertEqual(self.mining.pending, [pending])
        self.assertEqual((pending.bids[0][0], pending.schedule), (0, []))
        self.assertEqual((steps[-1]['step'], steps[-1]['replacements_planned']), ('submitted', 0))

    def test_the_schedule_is_made_before_the_transaction_is_handed_over(self):
        with mock.patch.object(keep_mining, 'replacement_schedule', side_effect=ArithmeticError):
            with self.assertRaises(ArithmeticError):
                printed(lambda: self.mining.submit('advance', b'\x01', 100_000, dict(start=3), self.now + 10))
        self.assertEqual((self.handed, self.mining.pending), ([], []))


class InterruptedRestartTests(StandIn):
    """Review finding (C07): a restart interrupted before it has taken up every saved epoch leaves the state
    file as the earlier run saved it, so a later start still proves the committed epoch."""

    def setUp(self):
        super().setUp()
        self.kept = self.values('0x' + 'cd' * 32)
        latest = self.latest(3)
        self.committed = dict(
            epoch=3, phase='committed', identity=self.mining.identity(3), start=latest['start'],
            commit_deadline=latest['commit_deadline'], proof_deadline=latest['proof_deadline'],
            commitment='0x' + 'cd' * 32, values_file=self.kept, committed=True, over=False, dead=False)
        self.earlier = dict(
            version=worker_state.STATE_VERSION, pid=1, chain_id=31337, mine=self.mining.mine,
            recipient=self.mining.recipient, epochs=None, taken=1, latest_epoch=3, outstanding=[], totals={},
            finished=False, stopped=True, computing=[], jobs=[self.committed])
        with open(os.path.join(self.dir, worker_state.STATE_FILE), 'w') as file:
            json.dump(self.earlier, file)
        mining = self.mining
        mining.begin = mining.preflight = lambda: None
        mining.deployed = lambda field, address: 1
        mining.read = self.read

    def read(self, calls, wait=True):
        answers = {'itemGas()': (21_000, 0), 'itemReserveGas()': (5_000,), 'maxCollections()': (8,),
                   'claim(uint256,address)': (0, 0, '0x' + '00' * 20), 'commitmentRecorded(uint256,bytes32)': (True,)}
        return [[answers[call[0]] for call in calls]]

    def restarted(self, interruption):
        self.mining.latest = mock.Mock(side_effect=interruption)
        with self.assertRaises(type(interruption)):
            printed(self.mining.run)
        return worker_state.WorkerDirectory(self.dir).read()

    def test_an_interrupt_while_waiting_for_the_latest_epoch_keeps_the_committed_epoch_in_the_state(self):
        state = self.restarted(KeyboardInterrupt())
        self.assertEqual(state['jobs'], [self.committed])
        self.assertEqual((state['taken'], state['latest_epoch']), (1, 3))
        self.assertTrue(os.path.exists(self.kept))

    def test_a_malformed_saved_epoch_after_the_committed_one_keeps_every_saved_epoch_in_the_state(self):
        # A saved epoch written without its identity is refused before any epoch is taken up, and the state
        # file is left exactly as the earlier run wrote it.
        older = {name: value for name, value in dict(self.committed, epoch=4).items() if name != 'identity'}
        path = os.path.join(self.dir, worker_state.STATE_FILE)
        with open(path, 'w') as file:
            json.dump(dict(self.earlier, jobs=[self.committed, older]), file)
        with open(path) as file:
            written = file.read()
        self.mining.latest = lambda: self.latest(4)
        with self.assertRaises(keep_mining.Refused) as refused:
            printed(self.mining.run)
        self.assertEqual((refused.exception.fields['code'], refused.exception.fields['field']), ('invalid_field', 'dir'))
        with open(path) as file:
            self.assertEqual(file.read(), written)
        self.assertTrue(os.path.exists(self.kept))


class WorkerCase(unittest.TestCase):
    """The worker run as a user runs it, one command at a time, against a disposable local chain of its own."""

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix='perp-miner-worker-')
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)
        self.chain = LocalChain(hardfork=HARDFORK)
        self.addCleanup(self.chain.close)
        self.settings = write_settings(self.dir, [(self.chain.url, True)], wait=(2, 2), proof_margin=3)
        key = secrets.token_bytes(32)
        self.sender = Account.from_key(key).address
        self.key_file = os.path.join(self.dir, 'sending-key')
        with open(self.key_file, 'w') as file:
            file.write('0x' + key.hex())
        os.chmod(self.key_file, 0o600)
        self.values = os.path.join(self.dir, 'values')
        self.recipient = address_of(f'{self.id()}: a recipient nobody holds a key for')

    def deploy(self):
        mine, _ = self.chain.deploy_mine(BUILT['code'], squarings=SCENE_SQUARINGS, rounds=64, work_window=12,
                                         proof_window=12, budget=10 ** 21 + 1)
        return mine

    def command(self, mine, *options):
        return [PYTHON, '-B', str(PROGRAM), '--settings', str(self.settings), '--mine', mine,
                '--recipient', self.recipient, '--sending-key-file', self.key_file, '--dir', self.values,
                '--computer', str(BUILT['computer']), '--poll-seconds', '0.2', *SHORT, *options]

    def run_worker(self, mine, *options):
        """Run the worker to its end; its exit status and the steps it printed."""
        done = subprocess.run(self.command(mine, *options), capture_output=True, text=True, timeout=60)
        return done.returncode, [json.loads(line) for line in done.stdout.splitlines()]

    def sent_by_sender(self):
        return int(self.chain.rpc('eth_getTransactionCount', [self.sender, 'latest']), 16)


class PreflightTests(WorkerCase):
    """Before it signs anything the worker checks the deployment and the sending key's funds."""

    def test_a_mine_address_with_no_code_is_refused_before_anything_is_signed(self):
        self.chain.fund(self.sender, 10 ** 21)
        status, steps = self.run_worker(address_of('no mine was ever deployed here'))
        self.assertEqual(status, 2, steps)
        refused = steps[-1]
        self.assertEqual((refused['step'], refused['code'], refused['field'], refused['sent']),
                         ('refused', 'no_code', 'mine', 'nothing_sent'))
        self.assertEqual(self.sent_by_sender(), 0)

    def test_a_sending_key_that_cannot_pay_for_one_epoch_at_the_highest_price_is_refused(self):
        mine = self.deploy()
        self.chain.fund(self.sender, 10 ** 15)
        status, steps = self.run_worker(mine, '--highest-gas-price', str(100 * GWEI))
        self.assertEqual(status, 2, steps)
        refused = steps[-1]
        self.assertEqual((refused['step'], refused['code'], refused['field'], refused['sent']),
                         ('refused', 'insufficient_funds', 'sending-key-file', 'nothing_sent'))
        # One epoch is a start, a seed fix and a `mine` carrying a proof, a commitment and collections: more
        # than a million gas, which at 100 gwei is more than the 0.001 of the gas token the key holds.
        self.assertEqual((refused['balance'], refused['highest_gas_price']), (str(10 ** 15), str(100 * GWEI)))
        self.assertGreater(int(refused['gas']), 1_000_000)
        self.assertEqual(int(refused['needed']), int(refused['gas']) * 100 * GWEI)
        self.assertEqual(self.sent_by_sender(), 0)


def control(command, directory, *options):
    """`keep_mining.py status` or `stop` for the worker of `directory`: its exit status and its one JSON line."""
    done = subprocess.run([PYTHON, '-B', str(PROGRAM), command, '--dir', str(directory), *options],
                          capture_output=True, text=True, timeout=120)
    lines = done.stdout.splitlines()
    return done.returncode, json.loads(lines[-1]) if lines else done.stderr


def processes_naming(text):
    """The processes on this machine whose command line contains `text`."""
    found = []
    for entry in os.listdir('/proc'):
        try:
            with open(f'/proc/{entry}/cmdline', 'rb') as file:
                if text.encode() in file.read():
                    found.append(int(entry))
        except (OSError, ValueError):
            pass
    return found


class ControlTests(WorkerCase):
    """`status` and `stop`, each one command that prints one JSON line, on a worker left running."""

    def test_status_while_running_and_a_stop_that_leaves_no_computing_program_behind(self):
        paced = PacedComputer(self.dir, BUILT['computer'], 60)      # computing for a minute
        miner = Miner(self.chain, self.dir, settings=self.settings, mine=self.deploy(), recipient=self.recipient,
                      computer=paced.path, program=PROGRAM, wei=10 ** 21)
        self.addCleanup(miner.close)
        miner.wait_for(lambda step: step['step'] == 'base')
        self.assertTrue(processes_naming(str(miner.values)))
        status, said = control('status', miner.values)
        self.assertEqual((status, said['step'], said['running'], said['pid']), (0, 'status', True, miner.process.pid))
        self.assertEqual(said['latest_epoch'], 1)
        self.assertEqual([(job['epoch'], job['phase']) for job in said['jobs']], [(1, 'computing')])
        status, said = control('stop', miner.values)
        self.assertEqual((status, said['step'], said['was_running'], said['stopped']), (0, 'stop', True, True))
        self.assertEqual(miner.finish(10), 0, miner.text)
        self.assertEqual(miner.steps[-1]['step'], 'stopped', miner.text)
        self.assertEqual(processes_naming(str(miner.values)), [])
        status, said = control('status', miner.values)
        self.assertEqual((status, said['running'], said['stopped']), (0, False, True))

    def test_status_of_a_directory_no_worker_has_used(self):
        status, said = control('status', self.values)
        self.assertEqual((status, said['step'], said['running'], said['jobs']), (0, 'status', False, []))


class StateFileTests(unittest.TestCase):
    """A worker state file this version did not write is refused as one JSON line, never a traceback."""

    def test_status_refuses_a_state_file_whose_jobs_lack_their_fields(self):
        directory = tempfile.mkdtemp(prefix='perp-miner-state-')
        self.addCleanup(shutil.rmtree, directory, ignore_errors=True)
        os.chmod(directory, 0o700)
        for state in (dict(version=1, jobs=[dict(epoch=3)]), dict(version=99, jobs=[]), [1, 2],
                      dict(version=1, jobs='none')):
            with open(os.path.join(directory, 'worker.json'), 'w') as file:
                json.dump(state, file)
            status, said = control('status', directory)
            self.assertEqual(status, 2, said)
            self.assertEqual((said['step'], said['code'], said['field']), ('refused', 'invalid_field', 'dir'), said)


class NonLocalChainTests(unittest.TestCase):
    """A chain that is neither the local one nor one with a checked configuration (chain 998,
    tests/test_perp_sending_chains.py) is mined on only when the command names its chain number. Every run here
    stops before a connection is opened: the sending key file does not exist."""

    SETTINGS = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                            'perp_services', 'chains', 'elysium-testnet.json')

    def run_worker(self, *options):
        missing = os.path.join(tempfile.gettempdir(), f'no-such-key-{secrets.token_hex(8)}')
        done = subprocess.run([PYTHON, '-B', str(PROGRAM), '--settings', self.SETTINGS, '--mine', '0x' + '11' * 20,
                               '--recipient', '0x' + '22' * 20, '--sending-key-file', missing,
                               '--dir', os.path.join(tempfile.gettempdir(), 'unused'), *options],
                              capture_output=True, text=True, timeout=60)
        return done.returncode, json.loads(done.stdout.splitlines()[-1])

    def test_without_the_option_a_public_test_network_is_refused(self):
        status, refused = self.run_worker()
        self.assertEqual((status, refused['code'], refused['field']), (2, 'not_a_local_chain', 'settings'))

    def test_naming_another_chain_number_is_no_opt_in(self):
        status, refused = self.run_worker('--non-local-chain-id', '31337')
        self.assertEqual((status, refused['code'], refused['field']), (2, 'not_a_local_chain', 'settings'))

    def test_naming_the_chain_number_of_the_settings_file_passes_the_local_chain_check(self):
        status, refused = self.run_worker('--non-local-chain-id', '99801')
        self.assertEqual((status, refused['code'], refused['field']), (2, 'invalid_field', 'sending-key-file'))


del TimingCase, TwoTransactions     # the runs are their subclasses; the bases themselves are not test cases


if __name__ == '__main__':
    unittest.main()
