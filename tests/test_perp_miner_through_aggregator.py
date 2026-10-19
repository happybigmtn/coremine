"""The miner that commits through an aggregator, left standing with what its constructor would have read.

No chain and no aggregator: the endpoints' comparison, the mine's reads, the aggregators' answers and the clock
are stand-ins the test sets, and what the program says is read from its JSON lines. The scenes on a local chain
are in `test_perp_aggregator.py`; these cover rules that a local chain's settings file does not reach.
"""
import contextlib
import io
import json
import types
import unittest
from unittest import mock

from eth_utils import keccak

from perp_miner import mine_through_aggregator as through
from perp_services.chain_settings import Settled

ZERO_ADDRESS = '0x' + '00' * 20
COMMITMENT = '0x' + 'cd' * 32
ROOT = keccak(b'\x00' + bytes.fromhex(COMMITMENT[2:]))    # the root of a list of one commitment
NOW = 1_000_000


def steps(action):
    """Run `action` and return what it returned and the JSON lines it printed."""
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        returned = action()
    return returned, [json.loads(line) for line in out.getvalue().splitlines()]


def standing(*, settled, settled_through, tip=0, payee=ZERO_ADDRESS, aggregators=('http://127.0.0.1:1',)):
    relayed = object.__new__(through.Relayed)
    relayed.settings = types.SimpleNamespace(settled=settled, chain_id=31337)
    relayed.comparison = types.SimpleNamespace(settled_through=lambda: settled_through, label='compared')
    relayed.mine = '0x' + '11' * 20
    relayed.args = types.SimpleNamespace(aggregator=list(aggregators))
    relayed.read = lambda calls: (((True,), (True,)), types.SimpleNamespace(block_number=110, block_timestamp=NOW))
    relayed.call = lambda *_, **__: (10 ** 24,)
    relayed.clock = lambda: NOW
    relayed.cutoff = NOW + 60
    relayed.tip, relayed.payee, relayed.aggregators = tip, payee, []
    relayed.waited = []
    relayed.waiting = lambda code, *_, **__: relayed.waited.append(code)
    return relayed


def check(relayed, recorded_at):
    return steps(lambda: relayed.checked(1, COMMITMENT, ROOT, 0, [], 'event', dict(block_number=recorded_at)))


BY_TAG = Settled('chain_tag', None, 'safe', 'accounting_only')
BY_COUNT = Settled('block_count', 3, None, 'accounting_only')


class SettledRootTest(unittest.TestCase):
    """A path is taken once the block that recorded its root is settled by the settings file's rule."""

    def test_by_a_chain_tag_a_root_recorded_at_or_below_the_tagged_block_is_settled(self):
        checked, said = check(standing(settled=BY_TAG, settled_through=100), recorded_at=100)
        self.assertEqual(checked, (True, ROOT, 0, []))
        (committed,) = [step for step in said if step['step'] == 'committed']
        self.assertIs(committed['settled'], True)

    def test_by_a_chain_tag_a_root_recorded_above_the_tagged_block_is_waited_for(self):
        relayed = standing(settled=BY_TAG, settled_through=100)
        checked, said = check(relayed, recorded_at=101)
        self.assertIsNone(checked)
        self.assertEqual(relayed.waited, ['not_settled'])
        self.assertEqual([step for step in said if step['step'] == 'committed'], [])

    def test_by_a_chain_tag_at_the_fallback_cutoff_an_unsettled_root_is_taken_and_said_to_be_unsettled(self):
        relayed = standing(settled=BY_TAG, settled_through=100)
        relayed.cutoff = NOW
        checked, said = check(relayed, recorded_at=101)
        self.assertEqual(checked, (True, ROOT, 0, []))
        (committed,) = [step for step in said if step['step'] == 'committed']
        self.assertIs(committed['settled'], False)

    def test_by_a_count_of_blocks_the_rule_is_unchanged(self):
        checked, _ = check(standing(settled=BY_COUNT, settled_through=108), recorded_at=108)
        self.assertEqual(checked, (True, ROOT, 0, []))
        relayed = standing(settled=BY_COUNT, settled_through=108)
        self.assertIsNone(check(relayed, recorded_at=109)[0])
        self.assertEqual(relayed.waited, ['not_settled'])


class PaidTipPayeeTest(unittest.TestCase):
    """A tip above zero is paid to a payee resolved before computing, never to nobody."""

    def begin(self, relayed, terms):
        with mock.patch.object(through.Run, 'begin'), mock.patch.object(through, 'ask', return_value=terms):
            return steps(relayed.begin)

    def test_a_positive_tip_with_no_payee_named_and_none_published_is_refused_before_computing(self):
        relayed = standing(settled=BY_COUNT, settled_through=0, tip=5, payee=None)
        with self.assertRaises(through.Refused) as refusal:
            self.begin(relayed, {})            # the aggregator gives no terms
        self.assertEqual((refusal.exception.fields['code'], refusal.exception.fields['field']),
                         ('invalid_field', 'payee'))

    def test_a_positive_tip_whose_published_payee_is_the_zero_address_is_refused(self):
        relayed = standing(settled=BY_COUNT, settled_through=0, tip=5, payee=None)
        with self.assertRaises(through.Refused) as refusal:
            self.begin(relayed, dict(chain_id=31337, mine=relayed.mine, payee=ZERO_ADDRESS))
        self.assertEqual(refusal.exception.fields['field'], 'payee')

    def test_a_positive_tip_takes_the_payee_the_aggregator_publishes(self):
        payee = '0x' + '22' * 20
        relayed = standing(settled=BY_COUNT, settled_through=0, tip=5, payee=None)
        _, said = self.begin(relayed, dict(chain_id=31337, mine=relayed.mine, payee=payee))
        self.assertEqual(relayed.payee.lower(), payee)
        self.assertEqual([step['payee'].lower() for step in said if step['step'] == 'relayer'], [payee])

    def test_a_gift_needs_no_payee(self):
        relayed = standing(settled=BY_COUNT, settled_through=0, tip=0, payee=None)
        self.begin(relayed, {})
        self.assertEqual(relayed.payee, ZERO_ADDRESS)


if __name__ == '__main__':
    unittest.main()
