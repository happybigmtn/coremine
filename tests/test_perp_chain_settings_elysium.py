"""The settings file of the Elysium test network, through the loader of ticket 190 (ticket 193).

Expected values are literals from the specification (docs/specs/prrp/decentralized-operation.md, sections 10.1 and
11; docs/specs/prrp/deployment-and-gates.md, section 4.1, item 3) and from the project's research report on Elysium
(docs/research/perp-expansion/launch/elysium-portability.md), never taken back from the loader.

Nothing here calls the endpoint the file names: the file is read from disk and nothing else is done with it.
"""
import json
import pathlib
import tempfile
import unittest

from perp_services.chain_settings import CHAINS, SCHEMA, InvalidChainSettings, load_chain_settings

ELYSIUM = CHAINS / 'elysium-testnet.json'
HYPEREVM = CHAINS / 'hyperevm-testnet.json'


class ElysiumFileTest(unittest.TestCase):
    def setUp(self):
        self.settings = load_chain_settings(ELYSIUM)
        self.document = json.loads(ELYSIUM.read_text())

    def test_it_meets_the_published_schema_and_names_it(self):
        # Loading is the check: the loader refuses a file that does not meet the schema.
        schema = json.loads(SCHEMA.read_text())
        self.assertEqual(self.document['schema'], schema['properties']['schema']['const'])
        self.assertEqual(self.document['schema'], 'prrp-chain-settings/1')
        self.assertEqual(set(self.document), set(schema['required']))

    def test_the_loader_does_refuse_this_file_when_it_is_damaged(self):
        damaged = dict(self.document, settled=dict(rule='chain_tag', tag='safe', used_for='quotes'))
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / 'settings.json'
            path.write_text(json.dumps(damaged))
            with self.assertRaises(InvalidChainSettings):
                load_chain_settings(path)

    def test_it_is_the_file_of_chain_number_99801(self):
        self.assertEqual((self.settings.name, self.settings.chain_id), ('Elysium test network', 99801))

    def test_settled_is_the_chains_own_safe_block_used_for_accounting_only(self):
        settled = self.settings.settled
        self.assertEqual((settled.rule, settled.tag, settled.blocks, settled.used_for),
                         ('chain_tag', 'safe', None, 'accounting_only'))

    def test_it_states_that_the_safe_block_is_never_used_for_a_quote_or_a_two_minute_deadline(self):
        said = self.settings.provenance['settled']
        self.assertIn('USED FOR ACCOUNTING ONLY', said)
        self.assertIn('NEVER FOR A PRICE, A QUOTE OR A TWO-MINUTE DEADLINE', said)
        # Why: how far it trailed when measured (decentralized-operation.md, section 10.1).
        self.assertIn('150 to 192 seconds', said)
        self.assertIn('establishes no finality', said)

    def test_the_miner_waits_from_nothing_to_ten_seconds_and_keeps_a_margin_of_fifteen_minutes(self):
        miner = self.settings.miner
        self.assertEqual((miner.start_wait_seconds_min, miner.start_wait_seconds_max), (0, 10))
        self.assertEqual(miner.proof_margin_seconds, 15 * 60)
        # The wait is shorter than HyperEVM's 30 seconds because a hash stays readable about 41 seconds.
        self.assertEqual(load_chain_settings(HYPEREVM).miner.start_wait_seconds_max, 30)
        self.assertIn('256 blocks, about 41 seconds', self.settings.provenance['miner'])

    def test_a_block_may_be_signed_on_for_fifteen_seconds(self):
        self.assertEqual(self.settings.signing_block_max_age_seconds, 15)

    def test_gas_is_paid_in_hype_and_there_is_one_kind_of_block(self):
        self.assertEqual((self.settings.gas_token.symbol, self.settings.gas_token.decimals), ('HYPE', 18))
        kind, = self.settings.block_kinds
        # 32,000,000 a block as the chain reported; blocks come faster than once a second.
        self.assertEqual((kind.gas_limit, kind.interval_seconds), (32_000_000, None))
        self.assertIs(self.settings.address_uses_one_block_kind_at_a_time, False)

    def test_the_one_default_endpoint_is_named_with_who_runs_it_and_is_not_trusted(self):
        endpoint, = self.settings.endpoints
        self.assertEqual(endpoint.url, 'https://testnet-rpc.elysium.kinetiq.xyz')
        self.assertIn('Kinetiq', endpoint.operator)
        self.assertIs(endpoint.trusted, False)
        self.assertIn('nothing is signed until the user adds a second endpoint', self.settings.provenance['endpoints'])

    def test_what_was_not_measured_is_left_empty_or_called_a_trial(self):
        self.assertIsNone(self.settings.pending_transactions_per_address)
        replacement = self.settings.stuck_transaction_replacement
        self.assertEqual(replacement['method'], 'same_sender_and_nonce_at_a_higher_gas_price')
        self.assertIsNone(replacement['least_gas_price_increase_percent'])
        self.assertIsNone(replacement['seconds_before_first_replacement'])
        for key in ('stuck_transaction_replacement', 'event_query_max_block_range'):
            self.assertIn('Unmeasured', self.settings.provenance[key], key)
        self.assertIn('Trial', self.settings.provenance['signing_block_max_age_seconds'])

    def test_every_setting_says_where_it_comes_from(self):
        settings = set(self.document) - {'schema', 'name', 'provenance'}
        self.assertLessEqual(settings, set(self.settings.provenance))

    def test_it_says_what_it_is_not(self):
        status = self.settings.provenance['status']
        self.assertIn('made no call to any Elysium endpoint', status)
        self.assertIn('shows nothing about Elysium', status)
        self.assertIn('No PRRP contract is deployed on this chain', status)
        self.assertIn('no reader of Hyperliquid\'s prices', status)


if __name__ == '__main__':
    unittest.main()
