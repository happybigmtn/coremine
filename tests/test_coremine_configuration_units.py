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
