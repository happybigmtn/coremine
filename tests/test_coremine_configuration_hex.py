"""Validated byte inputs must be identical in approval hashes and constructor ABI."""
import json
from pathlib import Path
import tempfile
import unittest
from eth_abi import decode
from coremine.configuration import load, constructor_arguments, fingerprints

ROOT = Path(__file__).resolve().parents[1]

class ConfigurationHex(unittest.TestCase):
    def test_optional_prefix_and_hex_case_preserve_exact_validated_bytes(self):
        original = json.loads((ROOT/'configurations/copper-local.json').read_text())
        # A nonzero root distinguishes loss/padding of one leading byte.
        original['airdrop_root'] = '0x' + 'a5' * 32
        with tempfile.TemporaryDirectory(prefix='coremine-hex-') as directory:
            path = Path(directory)/'config.json'
            path.write_text(json.dumps(original))
            expected = load(path)
            for prefix in ('0x', ''):
                for uppercase in (False, True):
                    offered = dict(original)
                    for field in ('modulus', 'airdrop_root'):
                        raw = original[field][2:]
                        offered[field] = prefix + (raw.upper() if uppercase else raw)
                    with self.subTest(prefix=prefix, uppercase=uppercase):
                        path.write_text(json.dumps(offered))
                        actual = load(path)
                        self.assertEqual(actual, expected)
                        self.assertEqual(fingerprints(actual), fingerprints(expected))
                        self.assertEqual(constructor_arguments(actual), constructor_arguments(expected))
                        values = decode(['bytes']+['uint256']*7+['bytes32','(string,string,uint256)'], constructor_arguments(actual))
                        self.assertEqual(len(values[0]), 256)
                        self.assertEqual(values[0], bytes.fromhex(original['modulus'][2:]))
                        self.assertEqual(values[-2], bytes.fromhex(original['airdrop_root'][2:]))
