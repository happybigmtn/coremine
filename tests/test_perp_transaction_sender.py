"""The one transaction sender of the EVM programs (`perp_services/transaction_sender.py`).

`mine_epoch.py`, `keep_mining.py`, `mine_through_aggregator.py` and the aggregator send through it: it owns the gas
limit, the price bid, the nonce, the decoding of a refusal, the rule that a hand-over without an answer is "sent,
outcome unknown", and the answer to "what would this cost at most". Every endpoint here is a stand-in that records
what it was asked; nothing opens a connection.
"""
import unittest
from types import SimpleNamespace

from eth_account import Account
from eth_utils import keccak

from perp_services.chain_view import RpcError
from perp_services.transaction_sender import ONE_SHOT, NotSent, Pricing, Sender

MINE = '0x' + '11' * 20
WORK_WINDOW_CLOSED = keccak(text='WorkWindowClosed(uint256,uint256)')[:4]
REFUSALS = {WORK_WINDOW_CLOSED: 'work_window_closed'}


def settings(*gas_limits):
    return SimpleNamespace(chain_id=31337, block_kinds=[SimpleNamespace(gas_limit=limit) for limit in gas_limits])


class Endpoint:
    """Answers what a node answers; `answers` overrides a method with a value, or an exception to raise."""

    def __init__(self, estimate=100_000, price=10, nonce=5, **answers):
        self.asked, self.answers = [], dict(eth_estimateGas=hex(estimate), eth_gasPrice=hex(price),
                                            eth_getTransactionCount=hex(nonce), eth_getBalance=hex(10 ** 18),
                                            eth_sendRawTransaction='0x' + 'aa' * 32,
                                            eth_getTransactionReceipt=None, eth_getTransactionByHash=None)
        self.answers.update(answers)

    def __call__(self, method, params):
        self.asked.append((method, params))
        answer = self.answers[method]
        if isinstance(answer, BaseException):
            raise answer
        return answer(params) if callable(answer) else answer


class Clock:
    def __init__(self):
        self.now = 1000.0

    def __call__(self):
        return self.now

    def pause(self):
        self.now += 1


def sender(*endpoints, pricing=ONE_SHOT, gas_limits=(30_000_000,)):
    account = Account.create()
    return Sender(account, settings(*gas_limits), list(endpoints) or [Endpoint()], refusals=REFUSALS,
                  pricing=pricing), account


class GasLimitTests(unittest.TestCase):
    def test_the_limit_is_the_estimate_from_the_sender_on_pending_and_a_quarter_more_at_least_200000(self):
        endpoint = Endpoint(estimate=100_000)
        sending, account = sender(endpoint)
        self.assertEqual(sending.gas_limit(MINE, b'\x01\x02'), 300_000)
        self.assertEqual(sending.limit_for(2_000_000), 2_500_000)
        self.assertEqual(sending.limit_for(15_000_000), 18_750_000)    # a long list is not given a whole block
        self.assertEqual(endpoint.asked, [('eth_estimateGas', [{'from': account.address, 'to': MINE,
                                                                'data': '0x0102'}, 'pending'])])

    def test_the_limit_is_never_above_the_largest_kind_of_block(self):
        sending, _ = sender(Endpoint(estimate=900_000), gas_limits=(500_000, 1_000_000))
        self.assertEqual(sending.gas_limit(MINE, b'\x01'), 1_000_000)
        self.assertEqual(sending.limit_for(1_200_000), 1_200_000)     # never below what the node estimated

    def test_a_refusal_in_simulation_is_named_by_the_mines_code(self):
        reason = '0x' + WORK_WINDOW_CLOSED.hex() + '00' * 64
        for data, code in ((reason, 'work_window_closed'), ('0x12345678', 'refused_in_simulation'),
                           (None, 'refused_in_simulation')):
            with self.subTest(code=code):
                sending, _ = sender(Endpoint(eth_estimateGas=RpcError(dict(code=3, message='reverted', data=data))))
                with self.assertRaises(NotSent) as refused:
                    sending.gas_limit(MINE, b'\x01')
                self.assertEqual((refused.exception.code, refused.exception.simulated), (code, True))
                self.assertEqual(refused.exception.reason, (data or '0x')[:10])

    def test_an_endpoint_that_does_not_answer_the_estimate_leaves_nothing_sent_and_unavailable(self):
        sending, _ = sender(Endpoint(eth_estimateGas=OSError('timed out')))
        with self.assertRaises(NotSent) as refused:
            sending.gas_limit(MINE, b'\x01')
        self.assertEqual((refused.exception.code, refused.exception.simulated), ('unavailable', False))


class PriceTests(unittest.TestCase):
    def test_a_one_shot_sender_bids_twice_the_price_seen_and_no_more(self):
        sending, _ = sender(Endpoint(price=10))
        self.assertEqual(sending.bids(), (20, 20))

    def test_a_replacing_sender_starts_at_the_price_seen_and_rises_to_the_highest(self):
        self.assertEqual(sender(Endpoint(price=10), pricing=Pricing(1, 8))[0].bids(), (10, 80))
        self.assertEqual(sender(Endpoint(price=10), pricing=Pricing(1, 8, highest=50))[0].bids(), (10, 50))
        self.assertEqual(sender(Endpoint(price=10), pricing=Pricing(1, 8, highest=5))[0].bids(), (5, 5))

    def test_the_most_a_transaction_costs_is_its_limit_at_the_highest_bid(self):
        sending, _ = sender(Endpoint(estimate=100_000, price=10), pricing=Pricing(1, 8))
        self.assertEqual(sending.max_cost(gas=400_000), 400_000 * 80)
        self.assertEqual(sending.max_cost(to=MINE, data=b'\x01'), 300_000 * 80)

    def test_the_cost_asked_before_sending_is_estimated_as_the_send_estimates_it(self):
        asking, sending = Endpoint(), Endpoint()
        priced, account = sender(asking)
        priced.max_cost(to=MINE, data=b'\x01')
        sent = Sender(account, settings(30_000_000), [sending], refusals=REFUSALS)
        sent.send(MINE, b'\x01', receipt_seconds=0, clock=Clock(), pause=lambda: None)
        estimate = [params for method, params in asking.asked if method == 'eth_estimateGas']
        self.assertEqual(estimate, [params for method, params in sending.asked if method == 'eth_estimateGas'])


class NonceTests(unittest.TestCase):
    def test_the_nonce_is_the_lowest_the_node_does_not_count_that_no_pending_transaction_holds(self):
        sending, _ = sender(Endpoint(nonce=5))
        self.assertEqual(sending.nonce(), 5)
        self.assertEqual(sending.nonce(held={5, 6, 8}), 7)


class HandOverTests(unittest.TestCase):
    def test_the_first_endpoint_that_takes_the_transaction_has_it(self):
        refusing = Endpoint(eth_sendRawTransaction=RpcError('nonce too low'))
        taking = Endpoint()
        sending, _ = sender(refusing, taking)
        handed = sending.hand_over(MINE, b'\x01', 5, 400_000, 20)
        self.assertEqual((handed.transaction, handed.answered), ('0x' + 'aa' * 32, True))

    def test_a_hand_over_no_endpoint_answered_is_sent_with_its_outcome_unknown_under_the_hash_computed_here(self):
        sending, account = sender(Endpoint(eth_sendRawTransaction=OSError('reset')),
                                  Endpoint(eth_sendRawTransaction=RpcError('already known')))
        handed = sending.hand_over(MINE, b'\x01', 5, 400_000, 20)
        signed = account.sign_transaction(dict(to=bytes.fromhex(MINE[2:]), data='0x01', value=0, chainId=31337,
                                               nonce=5, gas=400_000, gasPrice=20))
        self.assertEqual((handed.transaction, handed.answered), ('0x' + signed.hash.hex().removeprefix('0x'), False))

    def test_every_endpoint_refusing_the_transaction_is_nothing_sent(self):
        sending, _ = sender(Endpoint(eth_sendRawTransaction=RpcError('underpriced')))
        with self.assertRaises(NotSent) as refused:
            sending.hand_over(MINE, b'\x01', 5, 400_000, 20)
        self.assertEqual((refused.exception.code, refused.exception.simulated), ('unavailable', False))
        self.assertIn('underpriced', str(refused.exception))


class SendTests(unittest.TestCase):
    def test_a_receipt_shown_in_time_is_sent_known(self):
        receipt = dict(status='0x1', blockNumber='0x7')
        sending, _ = sender(Endpoint(eth_getTransactionReceipt=receipt))
        sent = sending.send(MINE, b'\x01', receipt_seconds=5, clock=Clock(), pause=lambda: None)
        self.assertEqual((sent.transaction, sent.receipt, sent.sent), ('0x' + 'aa' * 32, receipt, 'sent_known'))

    def test_without_a_receipt_it_is_told_once_and_waited_for_until_its_deadline(self):
        clock, told = Clock(), []
        endpoint = Endpoint()
        sending, _ = sender(endpoint)
        sent = sending.send(MINE, b'\x01', receipt_seconds=3, until=1010, clock=clock, pause=clock.pause,
                            told=told.append)
        self.assertEqual((sent.receipt, sent.sent), (None, 'sent_unknown'))
        self.assertEqual(told, ['0x' + 'aa' * 32])
        self.assertGreaterEqual(clock.now, 1010)

    def test_a_receipt_that_cannot_be_read_is_no_receipt(self):
        clock = Clock()
        sending, _ = sender(Endpoint(eth_getTransactionReceipt=OSError('reset')))
        sent = sending.send(MINE, b'\x01', receipt_seconds=2, clock=clock, pause=clock.pause)
        self.assertEqual(sent.sent, 'sent_unknown')


class WhereaboutsTests(unittest.TestCase):
    def test_a_transaction_is_held_while_an_endpoint_counts_its_nonce_as_waiting_or_shows_it(self):
        counts = lambda latest, pending: (lambda params: hex(latest if params[1] == 'latest' else pending))
        self.assertTrue(sender(Endpoint(eth_getTransactionCount=counts(5, 6)))[0].held(['0x01'], nonce=5))
        self.assertFalse(sender(Endpoint(eth_getTransactionCount=counts(6, 6)))[0].held(['0x01'], nonce=5))
        self.assertTrue(sender(Endpoint(eth_getTransactionByHash=dict(hash='0x01')))[0].held(['0x01']))
        self.assertFalse(sender(Endpoint())[0].held(['0x01']))

    def test_an_endpoint_that_does_not_answer_leaves_a_transaction_held_unless_another_says_it_is_gone(self):
        failing = Endpoint(eth_getTransactionByHash=OSError('reset'))
        self.assertTrue(sender(failing)[0].held(['0x01']))
        self.assertFalse(sender(failing, Endpoint())[0].held(['0x01']))
        self.assertTrue(sender(failing, Endpoint(eth_getTransactionByHash=dict(hash='0x01')))[0].held(['0x01']))


if __name__ == '__main__':
    unittest.main()
