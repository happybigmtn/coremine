"""Financial configuration must preserve every supplied integer without coercion."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
from eth_abi import decode
from coremine.configuration import constructor_arguments, fingerprints, load

ROOT = Path(__file__).resolve().parents[1]
FIELDS = ('chain_id', 'epoch_budget', 'work_window', 'proof_window', 'era_length',
          'squarings', 'primality_rounds', 'earliest_start', 'airdrop_ceiling', 'decimals')


class ConfigurationUnits(unittest.TestCase):
    def setUp(self):
        self.original = json.loads((ROOT / 'configurations/copper-local.json').read_text())
        self.directory = tempfile.TemporaryDirectory(prefix='coremine-config-')
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name) / 'configuration.json'

    def read(self, data):
        self.path.write_text(json.dumps(data))
        return load(self.path)

    def test_json_floats_booleans_and_noncanonical_decimal_spellings_are_refused(self):
        for field in FIELDS:
            for value in (True, False, 1.5, 18.0, '01', '+1', '-1', ' 1', '1 ', '1.0', '1e3', '0x10', '', None):
                with self.subTest(field=field, value=value):
                    offered = copy.deepcopy(self.original)
                    offered[field] = value
                    with self.assertRaisesRegex(ValueError, field):
                        self.read(offered)

    def test_negative_or_overflowing_integers_and_strings_are_refused(self):
        for field in FIELDS:
            for value in (-1, 1 << 256, str(1 << 256), '9' * 10000):
                with self.subTest(field=field, value=repr(value)[:80]):
                    offered = copy.deepcopy(self.original)
                    offered[field] = value
                    with self.assertRaisesRegex(ValueError, field):
                        self.read(offered)

    def test_canonical_strings_and_integers_bind_the_same_exact_deployment_values(self):
        integers = self.original | {field: int(self.original[field]) for field in FIELDS}
        strings = self.original | {field: str(self.original[field]) for field in FIELDS}
        left, right = self.read(integers), self.read(strings)
        self.assertEqual(left, right)
        self.assertEqual(fingerprints(left), fingerprints(right))
        self.assertEqual(constructor_arguments(left), constructor_arguments(right))
        decoded = decode(['bytes'] + ['uint256'] * 7 + ['bytes32', '(string,string,uint256)'],
                         constructor_arguments(right))
        self.assertEqual(decoded[1:8], tuple(integers[field] for field in
            ('squarings', 'work_window', 'proof_window', 'epoch_budget', 'era_length',
             'primality_rounds', 'earliest_start')))
        self.assertEqual(decoded[-1], (integers['name'], integers['symbol'], integers['airdrop_ceiling']))

    def test_native_consumer_and_reference_bounds_are_enforced_before_approval(self):
        for field, value in (('chain_id', 1 << 63), ('squarings', 1 << 63),
                             ('work_window', 1 << 63), ('proof_window', 1 << 63),
                             ('earliest_start', 1 << 63), ('epoch_budget', 0),
                             ('epoch_budget', 1 << 88)):
            with self.subTest(field=field, value=value):
                with self.assertRaisesRegex(ValueError, field):
                    self.read(self.original | {field: value})

    def test_window_addition_and_combined_lifetime_ceiling_are_checked(self):
        maximum = (1 << 63) - 1
        data = self.original | {'earliest_start': maximum - 24}
        self.assertEqual(self.read(data)['earliest_start'], maximum - 24)
        with self.assertRaisesRegex(ValueError, 'deadline'):
            self.read(data | {'earliest_start': maximum - 23})
        with self.assertRaisesRegex(ValueError, 'Combined lifetime'):
            self.read(self.original | {'airdrop_ceiling': (1 << 256) - 1})
        with self.assertRaisesRegex(ValueError, 'arithmetic bound'):
            self.read(self.original | {'era_length': ((1 << 256)-1)//2//int(self.original['epoch_budget'])+1})


class SuppliedStartupData(unittest.TestCase):
    """SOURCE ONLY controls; new startup validator has not been executed."""
    def offered(self):
        from coremine.configuration import validate_configuration
        config = json.loads((ROOT / 'configurations/copper-local.json').read_text())
        accounts = {name: '0x' + byte * 20 for name, byte in
                    [('mine', '11'), ('token', '22'), ('payer', '33'), ('signer', '33'), ('recipient', '44')]}
        manifest = {'version': 1, 'configuration': config, 'genesis': '0x' + 'aa' * 32,
                    'mine_code_sha256': '0x' + 'bb' * 32, 'token_code_sha256': '0x' + 'cc' * 32,
                    **accounts, 'maximum_transaction_fee': '10', 'maximum_lifecycle_fee': '30'}
        hashes = fingerprints(validate_configuration(config))
        observed = {key: manifest[key] for key in ('genesis', 'mine', 'token', 'mine_code_sha256',
                    'token_code_sha256', 'payer', 'signer', 'recipient')}
        observed.update(chain_id=config['chain_id'], mine_fingerprint=hashes['mine'], token_fingerprint=hashes['token'],
            financials={'balance': '50', 'refundable_deposits': '10', 'reserve': '10',
                        'transaction_fee': '5', 'lifecycle_fee': '30'},
            directory={'exists': True, 'is_directory': True, 'absolute': True,
                       'owner_matches': True, 'symlink': False, 'mode': 0o700})
        return manifest, observed

    def check(self, manifest, observed, code=None):
        from coremine.configuration import validate_startup_data
        before = copy.deepcopy((manifest, observed))
        outcome = validate_startup_data(manifest, observed)
        self.assertEqual((manifest, observed), before)
        self.assertIs(outcome['ready_to_mine'], False)
        self.assertEqual(outcome['runtime_admission'], 'pending')
        self.assertEqual(outcome['refusals'], [] if code is None else [code])
        self.assertEqual(outcome['supplied_data'], 'consistent' if code is None else 'refused')
        self.assertNotIn('0x', json.dumps(outcome))
        return outcome

    def test_matching_supplied_facts_are_never_runtime_admission(self):
        manifest, observed = self.offered()
        self.check(manifest, observed)
        self.assertEqual(len(self.check(manifest, observed)['pending_checks']), 5)

    def test_each_chain_code_account_and_configuration_binding_is_required(self):
        for key in ('chain_id', 'genesis', 'mine', 'token', 'mine_code_sha256', 'token_code_sha256',
                    'payer', 'signer', 'recipient', 'mine_fingerprint', 'token_fingerprint'):
            manifest, observed = self.offered()
            observed[key] = 1 if key == 'chain_id' else 'untrusted-private-input'
            with self.subTest(key=key):
                self.check(manifest, observed, 'invalid_observations')

    def test_missing_unknown_lossy_shared_and_secret_fields_refuse_without_echo(self):
        for change in ('missing', 'unknown', 'float', 'bool', 'units', 'shared', 'bad_name'):
            manifest, observed = self.offered()
            if change == 'missing': del manifest['genesis']
            if change == 'unknown': manifest['private_key'] = 'sensitive-secret-never-output'
            if change == 'float': manifest['configuration']['epoch_budget'] = 1.5
            if change == 'bool': manifest['configuration']['chain_id'] = True
            if change == 'units': manifest['configuration']['decimals'] = 6
            if change == 'shared': manifest['configuration']['mode'] = 'shared'
            if change == 'bad_name': manifest['configuration']['name'] = ['not-a-token-name']
            outcome = self.check(manifest, observed, 'invalid_manifest')
            self.assertNotIn('sensitive', json.dumps(outcome))

    def test_supplied_funds_caps_overflow_and_private_directory_metadata(self):
        for key, value, code in [('balance', '49', 'insufficient_supplied_balance'),
                ('transaction_fee', '11', 'fee_cap_exceeded'), ('lifecycle_fee', '31', 'fee_cap_exceeded'),
                ('refundable_deposits', str((1 << 256)-1), 'invalid_financials'),
                ('balance', True, 'invalid_financials'), ('reserve', '01', 'invalid_financials')]:
            manifest, observed = self.offered(); observed['financials'][key] = value
            with self.subTest(key=key, value=value): self.check(manifest, observed, code)
        for key, value in [('mode', 0o755), ('symlink', True), ('owner_matches', False),
                           ('exists', False), ('absolute', 1), ('is_directory', False)]:
            manifest, observed = self.offered(); observed['directory'][key] = value
            with self.subTest(key=key): self.check(manifest, observed, 'unsafe_supplied_directory')


    def test_each_hex_field_json_shape_is_redacted_before_legacy_validation(self):
        for field in ('modulus', 'airdrop_root'):
            for invalid in (None, True, False, 0, 1.5, [], {}, [['a', 'b']], '', '0x', 'not-hex'):
                manifest, observed = self.offered()
                manifest['configuration'][field] = invalid
                with self.subTest(field=field, value=invalid):
                    self.check(manifest, observed, 'invalid_manifest')

    def test_configuration_objects_preserve_canonical_values_and_file_shapes_reject(self):
        from coremine.configuration import validate_configuration
        manifest, _ = self.offered()
        original = manifest['configuration']
        canonical = validate_configuration(original)
        self.assertEqual(validate_configuration(canonical), canonical)
        self.assertEqual(fingerprints(validate_configuration(canonical)), fingerprints(canonical))
        with tempfile.TemporaryDirectory(prefix='coremine-config-shape-') as directory:
            path = Path(directory) / 'configuration.json'
            path.write_text(json.dumps(original))
            self.assertEqual(load(path), canonical)
            for invalid in (list(original.items()), [], None, True, False, 0, 1.5, 'configuration'):
                with self.subTest(shape=type(invalid).__name__):
                    with self.assertRaisesRegex(ValueError, 'JSON object'):
                        validate_configuration(invalid)
                    path.write_text(json.dumps(invalid))
                    with self.assertRaisesRegex(ValueError, 'JSON object'):
                        load(path)
