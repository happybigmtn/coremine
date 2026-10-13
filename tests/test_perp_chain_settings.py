"""The settings file of a chain, through its loader.

Expected values are literals from the specification (docs/specs/prrp/relayer-and-services.md,
opening paragraph and section 9; docs/specs/prrp/decentralized-operation.md, sections 10.1 and 11),
never taken back from the loader.
"""
import copy
import json
from pathlib import Path
import tempfile
import unittest

from perp_services.chain_settings import CHAINS, SCHEMA, InvalidChainSettings, load_chain_settings

HYPEREVM = CHAINS / 'hyperevm-testnet.json'
LOCAL = CHAINS / 'local.json'


def loaded(document):
    """Load `document` the way a user's replacement file is loaded: from a file of its own."""
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / 'settings.json'
        path.write_text(json.dumps(document))
        return load_chain_settings(path)


def changed(path, change):
    document = json.loads(path.read_text())
    change(document)
    return document


class HyperEvmFileTest(unittest.TestCase):
    def setUp(self):
        self.settings = load_chain_settings(HYPEREVM)

    def test_the_position_page_read_budget_is_explicit_and_labeled_as_planning(self):
        self.assertEqual(self.settings.read_gas_budget, 2_700_000)
        self.assertIn('planning', self.settings.provenance['read_gas_budget'].lower())

    def test_it_is_the_file_of_the_test_network_and_names_who_runs_each_default_endpoint(self):
        self.assertEqual(self.settings.chain_id, 998)
        self.assertGreaterEqual(len(self.settings.endpoints), 1)
        for endpoint in self.settings.endpoints:
            self.assertTrue(endpoint.url.startswith('https://'))
            self.assertTrue(endpoint.operator)
            self.assertIs(endpoint.trusted, False)  # only the user marks an endpoint as trusted

    def test_it_holds_the_kinds_of_block_with_their_gas_limits(self):
        kinds = {kind.name: (kind.gas_limit, kind.interval_seconds) for kind in self.settings.block_kinds}
        self.assertEqual(kinds, {'small': (3_000_000, 1), 'large': (30_000_000, 60)})
        self.assertIs(self.settings.address_uses_one_block_kind_at_a_time, True)

    def test_it_holds_the_gas_token_and_how_many_transactions_an_address_may_have_waiting(self):
        self.assertEqual((self.settings.gas_token.symbol, self.settings.gas_token.decimals), ('HYPE', 18))
        self.assertEqual(self.settings.pending_transactions_per_address, 8)

    def test_a_block_may_be_signed_on_for_fifteen_seconds(self):
        self.assertEqual(self.settings.signing_block_max_age_seconds, 15)

    def test_settled_is_a_number_of_blocks_used_for_accounting_only(self):
        settled = self.settings.settled
        self.assertEqual((settled.rule, settled.used_for), ('block_count', 'accounting_only'))
        self.assertEqual(settled.blocks, 2)  # trial: the least depth the rule of ticket 07 can propose

    def test_it_holds_the_miners_waits_and_proof_margin(self):
        miner = self.settings.miner
        self.assertEqual((miner.start_wait_seconds_min, miner.start_wait_seconds_max), (0, 30))
        self.assertEqual(miner.proof_margin_seconds, 900)

    def test_it_says_how_a_stuck_transaction_is_replaced_and_how_wide_an_event_query_may_be(self):
        self.assertEqual(self.settings.stuck_transaction_replacement['method'],
                         'same_sender_and_nonce_at_a_higher_gas_price')
        self.assertGreaterEqual(self.settings.event_query_max_block_range, 1)

    def test_every_value_that_is_a_trial_or_unmeasured_says_so(self):
        document = json.loads(HYPEREVM.read_text())
        for name in ('settled', 'signing_block_max_age_seconds', 'miner', 'stuck_transaction_replacement',
                     'event_query_max_block_range', 'pending_transactions_per_address', 'block_kinds'):
            self.assertTrue(document['provenance'][name], name)


class LocalFileTest(unittest.TestCase):
    def test_on_a_local_chain_one_block_is_settled(self):
        settings = load_chain_settings(LOCAL)
        self.assertEqual(settings.chain_id, 31337)
        self.assertEqual((settings.settled.rule, settings.settled.blocks), ('block_count', 1))


class SchemaTest(unittest.TestCase):
    def test_the_schema_is_published_beside_the_files_and_both_shipped_files_name_it(self):
        schema = json.loads(SCHEMA.read_text())
        self.assertEqual(SCHEMA.parent, CHAINS)
        for path in (HYPEREVM, LOCAL):
            self.assertEqual(json.loads(path.read_text())['schema'], schema['properties']['schema']['const'])

    def test_every_item_the_specification_lists_is_required(self):
        # deployment-and-gates.md, section 4.1, item 3
        required = set(json.loads(SCHEMA.read_text())['required'])
        self.assertLessEqual({'chain_id', 'endpoints', 'gas_token', 'block_kinds',
                              'pending_transactions_per_address', 'stuck_transaction_replacement',
                              'signing_block_max_age_seconds', 'settled', 'miner',
                              'event_query_max_block_range'}, required)

    def refused(self, change, path=HYPEREVM):
        with self.assertRaises(InvalidChainSettings) as caught:
            loaded(changed(path, change))
        return str(caught.exception)

    def test_a_file_without_a_chain_number_is_refused_and_the_refusal_names_it(self):
        self.assertIn('chain_id', self.refused(lambda document: document.pop('chain_id')))

    def test_a_file_without_an_endpoint_is_refused(self):
        self.assertIn('endpoints', self.refused(lambda document: document.update(endpoints=[])))

    def test_an_endpoint_without_the_party_that_runs_it_is_refused(self):
        self.assertIn('operator', self.refused(lambda document: document['endpoints'][0].pop('operator')))

    def test_a_kind_of_block_without_a_gas_limit_is_refused(self):
        self.assertIn('gas_limit', self.refused(lambda document: document['block_kinds'][0].pop('gas_limit')))

    def test_a_chain_number_written_as_text_is_refused(self):
        self.assertIn('chain_id', self.refused(lambda document: document.update(chain_id='998')))

    def test_a_setting_the_schema_does_not_know_is_refused(self):
        self.assertIn('confirmation_depth', self.refused(lambda document: document.update(confirmation_depth=3)))

    def test_settled_after_no_blocks_is_refused(self):
        self.assertIn('settled', self.refused(lambda document: document['settled'].update(blocks=0)))

    def test_a_settled_rule_may_not_be_offered_for_anything_but_accounting(self):
        self.assertIn('used_for', self.refused(lambda document: document['settled'].update(used_for='quotes')))

    def test_two_endpoints_with_one_address_are_refused(self):
        def twice(document):
            document['endpoints'].append(copy.deepcopy(document['endpoints'][0]))
        self.assertIn('endpoints', self.refused(twice))

    def test_a_file_that_is_not_json_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'settings.json'
            path.write_text('chain_id: 998')
            with self.assertRaises(InvalidChainSettings):
                load_chain_settings(path)

    def test_the_schema_admits_a_chain_whose_settled_block_is_one_the_chain_names_itself(self):
        # decentralized-operation.md, section 10.1: the chain's own "safe" block on Elysium (ticket 193)
        def named(document):
            document['settled'] = dict(rule='chain_tag', tag='safe', used_for='accounting_only')
        settled = loaded(changed(HYPEREVM, named)).settled
        self.assertEqual((settled.rule, settled.tag, settled.blocks), ('chain_tag', 'safe', None))

    def test_a_user_may_replace_the_endpoints_and_mark_one_as_trusted(self):
        def own_node(document):
            document['endpoints'] = [dict(url='http://127.0.0.1:3001/evm', operator='the user', trusted=True)]
        endpoint, = loaded(changed(HYPEREVM, own_node)).endpoints
        self.assertEqual((endpoint.url, endpoint.operator, endpoint.trusted),
                         ('http://127.0.0.1:3001/evm', 'the user', True))


if __name__ == '__main__':
    unittest.main()
