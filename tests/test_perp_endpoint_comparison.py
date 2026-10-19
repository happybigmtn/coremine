"""The comparison of the user's endpoints, against scripted endpoints and a disposable local chain.

A scripted endpoint is a JSON-RPC transport that answers from a history written in the test, so
every expected block number, hash, timestamp and value below is a literal of the test. Rules:
docs/specs/prrp/interfaces.md, section 1.1; docs/specs/prrp/decentralized-operation.md, section 6.1;
cases: docs/specs/prrp/testing.md, "The client's view of the chain".
"""
import json
from pathlib import Path
from dataclasses import replace
import re
import tempfile
import unittest

from perp_services import chain_settings, endpoint_comparison
from perp_services.chain_settings import CHAINS, load_chain_settings
from perp_services.chain_view import RpcError
from perp_services.endpoint_comparison import (
    EndpointComparison, EndpointNotTrusted, EndpointsDisagree, NotSettled, StaleInput,
    UnsupportedSettledRule, WrongChain)
from scripts.perp_replace_blocks import LocalChain

ACCOUNT = '0x000000000000000000000000000000000000be03'
BALANCE = [('eth_getBalance', [ACCOUNT])]
PRICE_CALL = {'to': '0x00000000000000000000000000000000000000c1', 'data': '0x9d1b464a'}
WHICH_BLOCK = '0x4360005260206000f3'  # the chain view's probe: creation code that returns NUMBER
TRUE, INVENTED = 0xaa, 0xee
GENESIS_TIME = 1_000_000  # block 100; the true history adds one block every 2 seconds


def block_hash(number, history=TRUE):
    return f'0x{history:02x}{number:062x}'


class ScriptedEndpoint:
    """A transport over a written history: blocks 100 to `tip`, and what each read answers from which block on."""

    def __init__(self, *, tip=103, chain_id=998):
        self.chain_id = chain_id
        self.blocks = []
        self.tags = {}              # a chain tag such as 'safe' and the block number it names, or None
        self.answers = {}
        for number in range(100, tip + 1):
            self.add_block(GENESIS_TIME + 2 * (number - 100))

    def add_block(self, timestamp, history=TRUE):
        number = 100 + len(self.blocks)
        parent = self.blocks[-1]['hash'] if self.blocks else block_hash(99)
        self.blocks.append(dict(number=hex(number), hash=block_hash(number, history), parentHash=parent,
                                timestamp=hex(timestamp)))
        return self

    def say(self, method, params, value, since=100):
        """From block `since` on, `method(params)` answers `value`."""
        self.answers.setdefault((method, json.dumps(params)), {})[since] = value
        return self

    def _numbered(self, tag):
        if tag in self.tags:
            return self._numbered(hex(self.tags[tag])) if self.tags[tag] is not None else None
        number = len(self.blocks) + 99 if tag == 'latest' else int(tag, 16)
        return self.blocks[number - 100] if 100 <= number < 100 + len(self.blocks) else None

    def _pinned(self, pin):
        for block in self.blocks:
            if type(pin) is dict and block['hash'] == pin.get('blockHash'):
                return int(block['number'], 16)
        raise RpcError({'code': -32000, 'message': 'unknown block'})

    def __call__(self, method, params):
        if method == 'eth_chainId':
            return hex(self.chain_id)
        if method == 'eth_getBlockByNumber':
            return self._numbered(params[0])
        if method == 'eth_getBlockByHash':
            return next((block for block in self.blocks if block['hash'] == params[0]), None)
        number = self._pinned(params[-1])
        if method == 'eth_call' and params[0] == {'data': WHICH_BLOCK}:
            return f'0x{number:064x}'
        answers = self.answers[method, json.dumps(params[:-1])]
        return answers[max(since for since in answers if since <= number)]


def honest(**how):
    """The true history: the account holds 5 until block 102 and 7 from block 103; the price call answers 0x2a."""
    return (ScriptedEndpoint(**how).say('eth_getBalance', [ACCOUNT], '0x5').say('eth_getBalance', [ACCOUNT], '0x7', 103)
            .say('eth_call', [PRICE_CALL], '0x' + '00' * 31 + '2a'))


class Comparing:
    """A comparison over scripted endpoints, started from a settings file written for the test."""

    def __init__(self, *endpoints, trusted=False, settled_blocks=2, base='hyperevm-testnet.json', clock=GENESIS_TIME + 6,
                 settled_tag=None):
        document = json.loads((CHAINS / base).read_text())
        if settled_tag is not None:
            document['settled'] = dict(rule='chain_tag', tag=settled_tag, used_for='accounting_only')
            settled_blocks = None
        self.transports = {f'http://endpoint-{index}.test/': endpoint for index, endpoint in enumerate(endpoints)}
        document['endpoints'] = [dict(url=url, operator=f'party {index}', trusted=trusted)
                                 for index, url in enumerate(self.transports)]
        if settled_blocks is not None:
            document['settled']['blocks'] = settled_blocks
        self.document = document
        self.now = clock

    def start(self, clock=None):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'settings.json'
            path.write_text(json.dumps(self.document))
            settings = load_chain_settings(path)
        return EndpointComparison(settings, transport=self.transports.__getitem__,
                                  clock=clock or (lambda: self.now))


def comparison(*endpoints, **how):
    return Comparing(*endpoints, **how).start()


class StartTest(unittest.TestCase):
    def test_a_file_for_another_chain_number_than_the_endpoint_reports_refuses_to_start(self):
        with self.assertRaises(WrongChain) as refusal:
            comparison(honest(chain_id=31337))
        self.assertIn('998', str(refusal.exception))
        self.assertIn('31337', str(refusal.exception))

    def test_one_endpoint_of_another_chain_among_several_refuses_to_start(self):
        with self.assertRaises(WrongChain):
            comparison(honest(), honest(chain_id=999))

    def test_a_settled_rule_this_comparison_does_not_implement_refuses_to_start(self):
        settings = load_chain_settings(CHAINS / 'hyperevm-testnet.json')
        unsupported = replace(settings, settled=replace(settings.settled, rule='unsupported'))
        with self.assertRaises(UnsupportedSettledRule):
            EndpointComparison(unsupported)


class AgreementTest(unittest.TestCase):
    def test_two_endpoints_that_agree_return_the_values_with_the_block_and_the_label_compared(self):
        read = comparison(honest(), honest()).latest(BALANCE)
        self.assertEqual(read.values, ('0x7',))
        self.assertEqual((read.block_number, read.block_hash, read.block_timestamp),
                         (103, block_hash(103), 1_000_006))
        self.assertEqual((read.label, read.endpoints), ('compared', 2))

    def test_a_group_of_reads_is_answered_in_the_order_asked(self):
        read = comparison(honest(), honest()).latest([('eth_call', [PRICE_CALL]), ('eth_getBalance', [ACCOUNT])])
        self.assertEqual(read.values, ('0x' + '00' * 31 + '2a', '0x7'))

    def test_an_endpoint_one_block_behind_is_compared_at_the_block_both_have(self):
        read = comparison(honest(), honest(tip=102)).latest(BALANCE)
        self.assertEqual((read.block_number, read.block_hash, read.values, read.label),
                         (102, block_hash(102), ('0x5',), 'compared'))

    def test_a_true_block_hash_beside_a_false_balance_is_reported_and_no_value_is_returned(self):
        liar = ScriptedEndpoint().say('eth_getBalance', [ACCOUNT], '0x7000')
        self.assertEqual([block['hash'] for block in liar.blocks], [block['hash'] for block in honest().blocks])
        compared = comparison(honest(), liar)
        for ask in (compared.latest, compared.signing_inputs, compared.accounting,
                    lambda reads: compared.accounting(reads, block=101)):
            with self.assertRaises(EndpointsDisagree) as refusal:
                ask(BALANCE)
            self.assertEqual(refusal.exception.code, 'endpoints_disagree')

    def test_a_true_block_hash_beside_a_false_price_is_reported(self):
        liar = honest().say('eth_call', [PRICE_CALL], '0x' + '00' * 31 + '2b')
        with self.assertRaises(EndpointsDisagree):
            comparison(honest(), liar).signing_inputs([('eth_getBalance', [ACCOUNT]), ('eth_call', [PRICE_CALL])])

    def test_equal_values_from_blocks_with_different_hashes_are_reported(self):
        other = honest(tip=102).add_block(1_000_006, INVENTED).say('eth_getBalance', [ACCOUNT], '0x7', 103)
        with self.assertRaises(EndpointsDisagree):
            comparison(honest(), other).latest(BALANCE)

    def test_one_block_with_two_timestamps_is_reported(self):
        other = honest(tip=102).add_block(1_000_009).say('eth_getBalance', [ACCOUNT], '0x7', 103)
        self.assertEqual(other.blocks[-1]['hash'], block_hash(103))
        with self.assertRaises(EndpointsDisagree):
            comparison(honest(), other).latest(BALANCE)

    def test_one_endpoint_that_differs_among_three_is_reported(self):
        liar = honest().say('eth_getBalance', [ACCOUNT], '0x8', 103)
        with self.assertRaises(EndpointsDisagree):
            comparison(honest(), honest(), liar).latest(BALANCE)


class OneEndpointTest(unittest.TestCase):
    def test_every_answer_of_a_single_endpoint_is_labelled_unverified(self):
        compared = comparison(honest())
        latest, accounting = compared.latest(BALANCE), compared.accounting(BALANCE)
        self.assertEqual((latest.label, latest.endpoints, latest.values), ('unverified', 1, ('0x7',)))
        self.assertEqual((accounting.label, accounting.values), ('unverified', ('0x5',)))

    def test_values_to_sign_on_are_refused_from_a_single_endpoint_that_is_not_marked_as_trusted(self):
        with self.assertRaises(EndpointNotTrusted) as refusal:
            comparison(honest()).signing_inputs(BALANCE)
        self.assertEqual(refusal.exception.code, 'endpoint_not_trusted')

    def test_a_single_endpoint_marked_as_trusted_gives_values_to_sign_on_still_labelled_unverified(self):
        read = comparison(honest(), trusted=True).signing_inputs(BALANCE)
        self.assertEqual((read.values, read.block_number, read.label), (('0x7',), 103, 'unverified'))

    def test_two_endpoints_need_no_mark_to_give_values_to_sign_on(self):
        read = comparison(honest(), honest()).signing_inputs(BALANCE)
        self.assertEqual((read.values, read.block_number, read.block_hash, read.label),
                         (('0x7',), 103, block_hash(103), 'compared'))


class AgeTest(unittest.TestCase):
    """Block 103 is dated 1,000,006 and the file's limit is 15 seconds."""

    def test_a_block_exactly_as_old_as_the_limit_may_be_signed_on(self):
        self.assertEqual(comparison(honest(), honest(), clock=1_000_021).signing_inputs(BALANCE).values, ('0x7',))

    def test_a_block_older_than_the_limit_is_refused_with_stale_input(self):
        with self.assertRaises(StaleInput) as refusal:
            comparison(honest(), honest(), clock=1_000_022).signing_inputs(BALANCE)
        self.assertEqual(refusal.exception.code, 'stale_input')

    def test_the_limit_is_the_one_in_the_file(self):
        setup = Comparing(honest(), honest(), clock=1_000_022)
        setup.document['signing_block_max_age_seconds'] = 16
        self.assertEqual(setup.start().signing_inputs(BALANCE).block_number, 103)
        setup.document['signing_block_max_age_seconds'] = 3
        setup.now = 1_000_010
        with self.assertRaises(StaleInput):
            setup.start().signing_inputs(BALANCE)

    def test_a_trusted_single_endpoint_is_held_to_the_same_limit(self):
        with self.assertRaises(StaleInput):
            comparison(honest(), trusted=True, clock=1_000_022).signing_inputs(BALANCE)

    def test_a_block_dated_ahead_of_the_clients_clock_is_not_stale(self):
        self.assertEqual(comparison(honest(), honest(), clock=1_000_000).signing_inputs(BALANCE).block_number, 103)

    def test_a_read_for_accounting_is_never_refused_for_age(self):
        a_day_later = 1_000_006 + 86_400
        compared = comparison(honest(), honest(), clock=a_day_later)
        read = compared.accounting(BALANCE, block=101)
        self.assertEqual((read.block_number, read.block_hash, read.values, read.settled),
                         (101, block_hash(101), ('0x5',), True))
        self.assertEqual(compared.accounting(BALANCE).block_number, 102)
        with self.assertRaises(StaleInput):
            compared.signing_inputs(BALANCE)


class SettledTest(unittest.TestCase):
    def test_with_two_blocks_in_the_file_the_latest_settled_block_is_one_below_the_latest(self):
        compared = comparison(honest(), honest(), settled_blocks=2)
        read = compared.accounting(BALANCE)
        self.assertEqual((read.block_number, read.block_hash, read.block_timestamp, read.values, read.settled),
                         (102, block_hash(102), 1_000_004, ('0x5',), True))

    def test_with_four_blocks_in_the_file_it_is_three_below(self):
        self.assertEqual(comparison(honest(), honest(), settled_blocks=4).accounting(BALANCE).block_number, 100)

    def test_with_the_local_file_the_latest_block_is_settled(self):
        compared = comparison(honest(chain_id=31337), honest(chain_id=31337), settled_blocks=None, base='local.json')
        read = compared.accounting(BALANCE)
        self.assertEqual((read.block_number, read.values, read.settled), (103, ('0x7',), True))

    def test_a_read_for_accounting_that_names_a_block_not_yet_settled_is_refused(self):
        with self.assertRaises(NotSettled):
            comparison(honest(), honest(), settled_blocks=2).accounting(BALANCE, block=103)

    def test_a_block_is_settled_only_when_it_is_settled_on_every_endpoint(self):
        compared = comparison(honest(), honest(tip=102), settled_blocks=2)
        self.assertEqual(compared.accounting(BALANCE).block_number, 101)
        with self.assertRaises(NotSettled):
            compared.accounting(BALANCE, block=102)

    def test_values_to_sign_on_come_from_the_latest_block_and_say_that_it_is_not_settled(self):
        read = comparison(honest(), honest(), settled_blocks=2).signing_inputs(BALANCE)
        self.assertEqual((read.block_number, read.settled), (103, False))


class SettledThroughTest(unittest.TestCase):
    """The highest block settled on every endpoint, by either rule of the settings file."""

    def test_by_a_count_of_blocks_it_is_the_lowest_endpoints_latest_less_the_count_plus_one(self):
        self.assertEqual(comparison(honest(), honest(), settled_blocks=2).settled_through(), 102)
        self.assertEqual(comparison(honest(), honest(tip=102), settled_blocks=2).settled_through(), 101)
        self.assertEqual(comparison(honest(), honest(), settled_blocks=4).settled_through(), 100)

    def test_by_a_chain_tag_it_is_the_lowest_block_the_endpoints_name_by_that_tag(self):
        first, second = honest(), honest()
        first.tags['safe'], second.tags['safe'] = 102, 101
        self.assertEqual(comparison(first, second, settled_tag='safe').settled_through(), 101)

    def test_by_a_chain_tag_that_names_no_block_yet_nothing_is_settled(self):
        first, second = honest(), honest()
        first.tags['safe'], second.tags['safe'] = 102, None
        self.assertEqual(comparison(first, second, settled_tag='safe').settled_through(), -1)


def past_the_deadline(endpoint):
    """Two more blocks of the true history, 104 dated 1,000,008 and 105 dated 1,000,010."""
    return endpoint.add_block(1_000_008).add_block(1_000_010)


class DeadlineTest(unittest.TestCase):
    """The deadline is 1,000,007. In the true history block 104 (1,000,008) is the first at or after it."""
    DEADLINE = 1_000_007

    def test_a_settled_block_at_or_after_the_deadline_equal_on_every_endpoint_answers_yes(self):
        answer = comparison(past_the_deadline(honest()), past_the_deadline(honest())).deadline_passed(self.DEADLINE)
        self.assertIs(answer.passed, True)
        self.assertEqual((answer.block_number, answer.block_hash, answer.block_timestamp, answer.label),
                         (104, block_hash(104), 1_000_008, 'compared'))

    def test_a_block_dated_exactly_at_the_deadline_answers_yes(self):
        answer = comparison(past_the_deadline(honest()), past_the_deadline(honest())).deadline_passed(1_000_008)
        self.assertEqual((answer.passed, answer.block_number), (True, 104))

    def test_a_block_after_the_deadline_that_is_not_yet_settled_answers_no(self):
        # the latest block, 104, is dated after the deadline; the latest settled one, 103, is dated 1,000,006
        endpoints = [honest().add_block(1_000_008), honest().add_block(1_000_008)]
        answer = comparison(*endpoints).deadline_passed(self.DEADLINE)
        self.assertIs(answer.passed, False)
        self.assertEqual((answer.block_number, answer.block_timestamp), (103, 1_000_006))

    def test_the_answer_turns_to_yes_when_that_block_settles(self):
        endpoints = [honest().add_block(1_000_008), honest().add_block(1_000_008)]
        compared = comparison(*endpoints)
        self.assertIs(compared.deadline_passed(self.DEADLINE).passed, False)
        for endpoint in endpoints:
            endpoint.add_block(1_000_010)
        self.assertEqual(compared.deadline_passed(self.DEADLINE).block_number, 104)

    def test_one_endpoint_inventing_a_settled_block_after_the_deadline_beside_an_honest_one_is_reported(self):
        # The real deadline is still open: the true latest block, 103, is dated 1,000,006. The other
        # endpoint serves the true history and two blocks of its own dated after the deadline.
        inventing = honest().add_block(1_000_008, INVENTED).add_block(1_000_010, INVENTED)
        for endpoints in ([honest(), inventing], [inventing, honest()]):
            with self.assertRaises(EndpointsDisagree) as refusal:
                comparison(*endpoints).deadline_passed(self.DEADLINE)
            self.assertEqual(refusal.exception.code, 'endpoints_disagree')

    def test_one_endpoint_dating_a_true_block_after_the_deadline_is_reported(self):
        # the same number and hash for the latest settled block, 102, with an invented timestamp
        inventing = ScriptedEndpoint(tip=101).add_block(1_000_009).add_block(1_000_011)
        self.assertEqual(inventing.blocks[2]['hash'], block_hash(102))
        with self.assertRaises(EndpointsDisagree):
            comparison(honest(), inventing).deadline_passed(self.DEADLINE)

    def test_the_inventing_endpoint_alone_and_not_marked_as_trusted_gets_no_answer(self):
        inventing = honest().add_block(1_000_008, INVENTED).add_block(1_000_010, INVENTED)
        with self.assertRaises(EndpointNotTrusted):
            comparison(inventing).deadline_passed(self.DEADLINE)

    def test_a_single_endpoint_marked_as_trusted_answers_and_the_answer_is_labelled_unverified(self):
        answer = comparison(past_the_deadline(honest()), trusted=True).deadline_passed(self.DEADLINE)
        self.assertEqual((answer.passed, answer.block_number, answer.block_hash, answer.label),
                         (True, 104, block_hash(104), 'unverified'))

    def test_an_old_settled_block_still_answers_since_a_deadline_is_not_a_price(self):
        compared = comparison(past_the_deadline(honest()), past_the_deadline(honest()), clock=1_000_008 + 86_400)
        self.assertIs(compared.deadline_passed(self.DEADLINE).passed, True)


class LocalChainTest(unittest.TestCase):
    """Against a disposable Anvil, started on a free port and stopped here."""

    def start(self, *chains, trusted=False):
        """The client's clock is set to the time of the first node's latest block, read here."""
        setup = Comparing(*[chain.rpc for chain in chains], trusted=trusted, settled_blocks=None, base='local.json')
        return setup.start(lambda: int(chains[0].rpc('eth_getBlockByNumber', ['latest', False])['timestamp'], 16))

    def test_two_connections_to_one_node_agree_and_a_single_one_is_unverified(self):
        with LocalChain() as chain:
            chain.mine(2)
            _, height = chain.transfer(ACCOUNT, 7)
            self.assertEqual(height, 3)
            read = self.start(chain, chain).signing_inputs(BALANCE)
            self.assertEqual((read.values, read.block_number, read.block_hash, read.label, read.settled),
                             (('0x7',), 3, chain.block_hash(3), 'compared', True))
            self.assertEqual(self.start(chain).latest(BALANCE).label, 'unverified')
            with self.assertRaises(EndpointNotTrusted):
                self.start(chain).signing_inputs(BALANCE)
            before = self.start(chain, chain).accounting(BALANCE, block=2)
            self.assertEqual((before.values, before.block_hash), (('0x0',), chain.block_hash(2)))

    def test_two_nodes_with_histories_of_their_own_disagree(self):
        with LocalChain() as one, LocalChain() as other:
            for chain in (one, other):
                chain.mine(2)
            self.assertNotEqual(one.block_hash(2), other.block_hash(2))
            compared = self.start(one, other)
            with self.assertRaises(EndpointsDisagree):
                compared.latest(BALANCE)
            with self.assertRaises(EndpointsDisagree):
                compared.deadline_passed(0)

    def test_a_node_of_another_chain_number_refuses_to_start(self):
        with LocalChain(chain_id=998) as chain:
            with self.assertRaises(WrongChain):
                self.start(chain)


class SourceTest(unittest.TestCase):
    """No chain number, endpoint address or block size is written in the source of the new modules."""
    MODULES = (chain_settings, endpoint_comparison)

    def sources(self):
        return {module.__name__: Path(module.__file__).read_text() for module in self.MODULES}

    def test_no_value_of_a_settings_file_that_names_a_chain_an_endpoint_or_a_block_size_is_in_the_source(self):
        values = set()
        for path in CHAINS.glob('*.json'):
            if path == chain_settings.SCHEMA:
                continue
            document = json.loads(path.read_text())
            values |= {str(document['chain_id'])} | {endpoint['url'] for endpoint in document['endpoints']}
            values |= {str(kind['gas_limit']) for kind in document['block_kinds']}
        self.assertLessEqual({'998', '31337', '3000000', '30000000',
                              'https://998.rpc.thirdweb.com', 'https://hyperliquid-testnet.drpc.org'}, values)
        for name, source in self.sources().items():
            plain = source.replace('_', '')
            for value in values:
                self.assertNotIn(value, plain, f'{name} holds {value}')

    def test_the_source_holds_no_address_and_no_number_of_three_digits_or_more(self):
        for name, source in self.sources().items():
            self.assertEqual(re.findall(r'\w+://|\bwww\.|\b0x[0-9a-fA-F]+|\d[\d_]{2,}', source), [], name)

    def test_the_new_modules_reach_the_chain_only_through_the_shared_view(self):
        source = self.sources()[endpoint_comparison.__name__]
        self.assertIn('from perp_services.chain_view import', source)
        self.assertEqual(re.findall(r'^(?:import|from) (?:urllib|http|socket|requests|web3)\b.*$', source, re.M), [])


class SharedViewTest(unittest.TestCase):
    def test_every_name_the_measurement_scripts_import_from_the_shared_view_still_exists(self):
        import perp_services.chain_view as view
        imported = set()
        for script in Path(__file__).resolve().parents[1].glob('scripts/perp_*.py'):
            for names in re.findall(r'^from perp_services\.chain_view import (.+)$', script.read_text(), re.M):
                imported |= {name.strip() for name in names.split('#', 1)[0].split(',')}
        # The standalone kit extracts mining scripts only; preserve the complete
        # shared-view API check without requiring excluded exchange measurements.
        required = {'LOCAL_CHAIN_IDS', 'ChainViewError', 'http_rpc', 'EXECUTING_BLOCK', 'RpcError', 'ChainView'}
        self.assertTrue(imported)
        for name in required:
            self.assertTrue(hasattr(view, name), name)
        for name in imported:
            self.assertTrue(hasattr(view, name), name)


if __name__ == '__main__':
    unittest.main()
