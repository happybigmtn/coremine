"""Which chains a program that sends transactions accepts (PRRP first-playable ticket 04, upstreamed by Coremine ticket 10).

The seam is `perp_services.sending_chains.admit`, given a settings file as `load_chain_settings` reads it.
The local chain is accepted on this machine only. Chain 998 is accepted only through its checked
configuration, the shipped `perp_services/chains/hyperevm-testnet.json`: every fact of the chain must be the
checked one, and only the endpoints (with their operator labels and the name and provenance that describe
them) are the user's. Every other chain is refused.

Nothing here opens a connection or reads a key.
"""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from perp_services.chain_settings import CHAINS, load_chain_settings
from perp_services.sending_chains import (AGGREGATOR, CHECKED_CHAINS, CONFIGURED, LISTEN, LOCAL, OPTED_IN, RPC,
                                          NotAdmitted, admit, allowed, checked_chains)

CHECKED_998 = CHAINS / 'hyperevm-testnet.json'
ROOT = Path(__file__).resolve().parents[1]
ZERO_ADDRESS = '0x' + '00' * 20


def settings_like(path, change=None):
    """The settings file at `path`, changed by `change(document)`, written to a temporary file and loaded."""
    document = json.loads(Path(path).read_text())
    if change is not None:
        change(document)
    with tempfile.TemporaryDirectory(prefix='sending-chains-') as directory:
        written = Path(directory) / 'settings.json'
        written.write_text(json.dumps(document))
        return load_chain_settings(written)


def on_a_fork(document, url='http://127.0.0.1:18545'):
    document['endpoints'] = [dict(url=url, operator='an anvil fork of chain 998 on this machine', trusted=True)]


class LocalChainTests(unittest.TestCase):
    def test_the_local_chain_on_this_machine_is_admitted(self):
        self.assertEqual(admit(load_chain_settings(CHAINS / 'local.json')), 'local')

    def test_the_local_chain_number_at_an_endpoint_elsewhere_is_refused(self):
        settings = settings_like(CHAINS / 'local.json', lambda document: document['endpoints'][0].update(
            url='https://node.example.org'))
        with self.assertRaises(NotAdmitted) as refused:
            admit(settings)
        self.assertIn('node.example.org', str(refused.exception))


class CheckedChain998Tests(unittest.TestCase):
    def test_the_shipped_998_configuration_is_admitted(self):
        self.assertEqual(admit(load_chain_settings(CHECKED_998)), 'configured')

    def test_the_998_configuration_with_the_endpoints_of_a_local_fork_is_admitted(self):
        self.assertEqual(admit(settings_like(CHECKED_998, on_a_fork)), 'configured')

    def test_the_998_configuration_with_the_users_own_https_endpoint_is_admitted(self):
        settings = settings_like(CHECKED_998, lambda document: on_a_fork(document, 'https://rpc.example.org/998'))
        self.assertEqual(admit(settings), 'configured')

    def test_a_998_file_that_changes_a_fact_of_the_chain_is_refused_and_names_the_fact(self):
        changes = {
            'settled': lambda document: document['settled'].update(blocks=1),
            'block_kinds': lambda document: document['block_kinds'][0].update(gas_limit=30_000_000),
            'gas_token': lambda document: document['gas_token'].update(symbol='ETH'),
            'miner': lambda document: document['miner'].update(proof_margin_seconds=10),
            'signing_block_max_age_seconds': lambda document: document.update(signing_block_max_age_seconds=600),
        }
        for fact, change in changes.items():
            with self.subTest(fact=fact):
                with self.assertRaises(NotAdmitted) as refused:
                    admit(settings_like(CHECKED_998, change))
                self.assertIn(fact, str(refused.exception))

    def test_the_local_settings_relabelled_as_998_are_refused(self):
        settings = settings_like(CHAINS / 'local.json', lambda document: document.update(chain_id=998))
        with self.assertRaises(NotAdmitted):
            admit(settings)

    def test_a_998_endpoint_over_plain_http_away_from_this_machine_is_refused(self):
        for url in ('http://rpc.example.org', 'https://user:secret@rpc.example.org', 'https://rpc.example.org/#x'):
            with self.subTest(url=url):
                with self.assertRaises(NotAdmitted):
                    admit(settings_like(CHECKED_998, lambda document: on_a_fork(document, url)))


class UnconfiguredChainTests(unittest.TestCase):
    def test_a_shipped_settings_file_of_a_chain_with_no_checked_configuration_is_refused(self):
        with self.assertRaises(NotAdmitted) as refused:
            admit(load_chain_settings(CHAINS / 'elysium-testnet.json'))
        self.assertIn('99801', str(refused.exception))

    def test_the_998_configuration_relabelled_as_another_chain_is_refused(self):
        for chain_id in (999, 1, 42161):
            with self.subTest(chain_id=chain_id):
                with self.assertRaises(NotAdmitted):
                    admit(settings_like(CHECKED_998, lambda document: (on_a_fork(document),
                                                                      document.update(chain_id=chain_id))))


class LocalityRuleTests(unittest.TestCase):
    """The one rule for which addresses a program uses, by role: an endpoint of the settings file (`rpc`), an
    aggregator the relayed miner speaks to (`aggregator`), and an address a service listens on or answers to as
    its own (`listen`). "On this machine" has one meaning everywhere: `localhost` or an IP literal in the
    loopback range, 127.0.0.0/8 and ::1 (an IPv4-mapped loopback address included). A name or shorthand that a
    resolver might send to loopback is not on this machine by its spelling, and is refused."""

    TABLE = [
        # address, role, admission of the chain, allowed
        ('http://127.0.0.1:8545', RPC, LOCAL, True),
        ('http://127.0.0.2:8545', RPC, LOCAL, True),              # the whole loopback range is this machine
        ('http://localhost:8545/evm', RPC, LOCAL, True),
        ('http://LOCALHOST:8545', RPC, LOCAL, True),
        ('http://[::1]:8545', RPC, LOCAL, True),
        ('http://[::ffff:127.0.0.1]:8545', RPC, LOCAL, True),
        ('https://127.0.0.1:8545', RPC, LOCAL, True),
        ('http://127.1:8545', RPC, LOCAL, False),                 # shorthand: loopback only through a resolver
        ('http://0x7f000001:8545', RPC, LOCAL, False),
        ('http://0.0.0.0:8545', RPC, LOCAL, False),               # unspecified, not loopback
        ('http://localhost.:8545', RPC, LOCAL, False),
        ('http://localhost.example.org:8545', RPC, LOCAL, False),
        ('http://127.0.0.1.nip.io:8545', RPC, LOCAL, False),
        ('http://user@127.0.0.1:8545', RPC, LOCAL, False),
        ('http://[::1%25lo]:8545', RPC, LOCAL, False),
        ('http://127.0.0.1:8545/?key=1', RPC, LOCAL, False),
        ('ftp://127.0.0.1/', RPC, LOCAL, False),
        ('https://rpc.example.org', RPC, LOCAL, False),           # the local chain number is used here only
        ('https://rpc.example.org/998', RPC, CONFIGURED, True),
        ('http://rpc.example.org', RPC, CONFIGURED, False),
        ('http://127.0.0.2:8545', RPC, CONFIGURED, True),         # a fork of the chain on this machine
        ('https://user:secret@rpc.example.org', RPC, CONFIGURED, False),
        ('https://rpc.example.org/#x', RPC, CONFIGURED, False),
        ('https://rpc.example.org', RPC, OPTED_IN, True),
        ('http://rpc.example.org', RPC, OPTED_IN, False),
        ('http://127.0.0.1:9', AGGREGATOR, LOCAL, True),
        ('http://127.0.0.3:9', AGGREGATOR, LOCAL, True),
        ('https://aggregator.example.org', AGGREGATOR, LOCAL, False),
        ('https://aggregator.example.org', AGGREGATOR, CONFIGURED, True),
        ('http://aggregator.example.org', AGGREGATOR, CONFIGURED, False),
        ('https://aggregator.example.org', AGGREGATOR, OPTED_IN, False),   # remote aggregators: checked chains only
        ('127.0.0.1:9000', LISTEN, None, True),
        ('127.0.0.2', LISTEN, None, True),
        ('localhost:9000', LISTEN, None, True),
        ('[::1]:9000', LISTEN, None, True),
        ('aggregator.example.org:9000', LISTEN, None, False),     # a name made to resolve here: DNS rebinding
        ('127.0.0.1.evil.example', LISTEN, None, False),
        ('', LISTEN, None, False),
        (None, LISTEN, None, False),
    ]

    def test_the_table_of_ambiguous_addresses(self):
        for address, role, chain, expected in self.TABLE:
            with self.subTest(address=address, role=role, chain=chain):
                self.assertIs(allowed(address, role, chain), expected)

    def test_an_unknown_role_is_an_error_not_a_refusal(self):
        with self.assertRaises(ValueError):
            allowed('http://127.0.0.1:8545', 'relayer', LOCAL)

    def test_a_local_endpoint_refused_for_its_form_is_not_said_to_be_elsewhere(self):
        settings = settings_like(CHAINS / 'local.json', lambda document: document['endpoints'][0].update(
            url='http://user:secret@127.0.0.1:8545'))
        with self.assertRaises(NotAdmitted) as refused:
            admit(settings)
        self.assertIn('no credentials in the address', str(refused.exception))
        self.assertNotIn('on this machine only', str(refused.exception))

    def test_the_local_chain_at_any_loopback_address_is_admitted(self):
        settings = settings_like(CHAINS / 'local.json', lambda document: document['endpoints'][0].update(
            url='http://127.0.0.2:8545'))
        self.assertEqual(admit(settings), LOCAL)


class OptInTests(unittest.TestCase):
    """`--non-local-chain-id` is decided here too: it names the settings file's chain number again, and admits only
    a chain number that is neither the local one nor one with a checked configuration."""

    ELYSIUM = CHAINS / 'elysium-testnet.json'

    def test_the_opt_in_admits_an_unlisted_chain_whose_number_it_repeats(self):
        self.assertEqual(admit(load_chain_settings(self.ELYSIUM), opt_in=99801), OPTED_IN)

    def test_an_opt_in_of_another_number_is_no_opt_in(self):
        with self.assertRaises(NotAdmitted):
            admit(load_chain_settings(self.ELYSIUM), opt_in=31337)

    def test_the_opt_in_keeps_the_endpoint_rule(self):
        settings = settings_like(self.ELYSIUM, lambda document: document['endpoints'][0].update(
            url='http://rpc.example.org'))
        with self.assertRaises(NotAdmitted):
            admit(settings, opt_in=99801)

    def test_the_opt_in_does_not_take_the_local_chain_number_elsewhere(self):
        settings = settings_like(CHAINS / 'local.json', lambda document: document['endpoints'][0].update(
            url='https://node.example.org'))
        with self.assertRaises(NotAdmitted):
            admit(settings, opt_in=31337)

    def test_the_opt_in_does_not_pass_over_a_checked_configuration(self):
        settings = settings_like(CHECKED_998, lambda document: document['settled'].update(blocks=1))
        with self.assertRaises(NotAdmitted) as refused:
            admit(settings, opt_in=998)
        self.assertIn('settled', str(refused.exception))


class CheckedChainRegistryTests(unittest.TestCase):
    """Which public chains are checked is configuration data (`configurations/checked-chains.json`), not kit
    source: each entry names the configuration that ships the chain's settings file."""

    def registry(self, directory, entries):
        path = Path(directory) / 'checked-chains.json'
        path.write_text(json.dumps(entries))
        return path

    def test_the_shipped_registry_lists_998_for_the_prrp_configuration(self):
        self.assertEqual(json.loads(CHECKED_CHAINS.read_text()),
                         {'998': {'configuration': 'prrp', 'settings': 'perp_services/chains/hyperevm-testnet.json'}})
        self.assertEqual(checked_chains(), {998: CHECKED_998})

    def test_another_configuration_checks_its_own_chain_and_not_998(self):
        with tempfile.TemporaryDirectory(prefix='checked-chains-') as directory:
            shipped = Path(directory) / 'chain-4242.json'
            document = json.loads(CHECKED_998.read_text())
            document.update(chain_id=4242, name='another project\'s chain')
            shipped.write_text(json.dumps(document))
            registry = self.registry(directory, {'4242': {'configuration': 'copper', 'settings': str(shipped)}})
            self.assertEqual(admit(load_chain_settings(shipped), checked=registry), 'configured')
            with self.assertRaises(NotAdmitted) as refused:
                admit(load_chain_settings(CHECKED_998), checked=registry)
            self.assertIn('chain 4242 only', str(refused.exception))

    def test_a_registry_whose_settings_file_names_another_chain_is_refused(self):
        with tempfile.TemporaryDirectory(prefix='checked-chains-') as directory:
            registry = self.registry(directory, {'4242': {'configuration': 'copper', 'settings': str(CHECKED_998)}})
            with self.assertRaises(ValueError):
                checked_chains(registry)

    def test_a_registry_entry_without_its_configuration_or_with_a_non_canonical_chain_number_is_refused(self):
        for entries in ({'998': {'settings': str(CHECKED_998)}}, {'0998': {'configuration': 'prrp', 'settings':
                        str(CHECKED_998)}}, {'998': {'configuration': 'prrp', 'settings': str(CHECKED_998),
                                                     'extra': 1}}):
            with self.subTest(entries=entries), tempfile.TemporaryDirectory(prefix='checked-chains-') as directory:
                with self.assertRaises(ValueError):
                    checked_chains(self.registry(directory, entries))


class DriverTests(unittest.TestCase):
    """The direct miner drivers through their own entry points: a refused chain is refused before the key file is
    read; an admitted one goes on to read it. The relayed driver (`mine_through_aggregator.py`) is the same run."""

    def drive(self, program, settings, *more):
        done = subprocess.run(
            [sys.executable, '-B', str(ROOT / program), '--settings', str(settings), '--mine', ZERO_ADDRESS,
             '--recipient', ZERO_ADDRESS, '--sending-key-file', '/nonexistent/key', '--dir', '/nonexistent/values',
             *more], capture_output=True, text=True, cwd=ROOT)
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        (refusal,) = map(json.loads, done.stdout.splitlines())
        return refusal['step'], refusal['code'], refusal.get('field'), refusal['sent']

    def test_the_miner_drivers_admit_the_checked_998_configuration_and_go_on_to_the_key_file(self):
        for program in ('perp_miner/mine_epoch.py', 'perp_miner/keep_mining.py'):
            with self.subTest(program=program):
                self.assertEqual(self.drive(program, CHECKED_998),
                                 ('refused', 'invalid_field', 'sending-key-file', 'nothing_sent'))

    def test_the_miner_drivers_refuse_an_unconfigured_chain_before_the_key_file_is_read(self):
        for program in ('perp_miner/mine_epoch.py', 'perp_miner/keep_mining.py'):
            with self.subTest(program=program):
                self.assertEqual(self.drive(program, CHAINS / 'elysium-testnet.json'),
                                 ('refused', 'not_a_local_chain', 'settings', 'nothing_sent'))

    def test_the_relayed_driver_admits_the_checked_998_configuration_with_an_https_aggregator(self):
        for aggregator in ('https://aggregator.example.org', 'http://127.0.0.1:9'):
            with self.subTest(aggregator=aggregator):
                self.assertEqual(
                    self.drive('perp_miner/mine_through_aggregator.py', CHECKED_998, '--aggregator', aggregator),
                    ('refused', 'invalid_field', 'sending-key-file', 'nothing_sent'))

    def test_the_relayed_driver_refuses_a_plain_http_aggregator_elsewhere_on_998(self):
        self.assertEqual(
            self.drive('perp_miner/mine_through_aggregator.py', CHECKED_998, '--aggregator', 'http://aggregator.example.org'),
            ('refused', 'not_a_local_chain', 'aggregator', 'nothing_sent'))

    def test_the_relayed_driver_refuses_an_unconfigured_chain_before_the_key_file_is_read(self):
        self.assertEqual(
            self.drive('perp_miner/mine_through_aggregator.py', CHAINS / 'elysium-testnet.json',
                       '--aggregator', 'http://127.0.0.1:9'),
            ('refused', 'not_a_local_chain', 'settings', 'nothing_sent'))


if __name__ == '__main__':
    unittest.main()
