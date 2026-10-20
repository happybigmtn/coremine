"""The mine's interface as the EVM programs declare it (`perp_services/mine_interface.py`), held against the
contracts themselves, and the tree of `recordLeaves` the miner and the aggregator both compute.

The declarations are read from the core contracts' source: every error and event the programs name must be
declared there with the same argument types (an enum is a uint8 in the signature).
"""
import re
import unittest
from pathlib import Path

from eth_utils import keccak

from perp_services import mine_interface

ROOT = Path(__file__).resolve().parents[1]
SOURCES = [ROOT / 'contracts/perp/src/core/CoreMine.sol', ROOT / 'contracts/perp/src/chains/common/ChainRules.sol']
ENUMS = {'State', 'Step', 'SkipReason'}


def declared(kind):
    """The canonical signatures of the `kind` (error or event) declarations of the core sources."""
    found = set()
    for source in SOURCES:
        text = source.read_text()
        for name, arguments in re.findall(rf'\b{kind}\s+(\w+)\s*\(([^)]*)\)\s*;', text, re.S):
            types = [argument.split()[0] for argument in arguments.split(',') if argument.strip()]
            found.add(f'{name}({",".join("uint8" if t in ENUMS else t for t in types)})')
    return found


class DeclarationTests(unittest.TestCase):
    def test_every_refusal_and_skip_reason_is_an_error_the_mine_declares(self):
        errors = declared('error')
        for signature in [*mine_interface.REFUSAL_SIGNATURES, *mine_interface.SKIP_SIGNATURES]:
            with self.subTest(signature=signature):
                self.assertIn(signature, errors)

    def test_every_event_read_is_one_the_mine_declares(self):
        events = declared('event')
        for signature in mine_interface.EVENT_SIGNATURES:
            with self.subTest(signature=signature):
                self.assertIn(signature, events)

    def test_the_interface_version_is_the_mines(self):
        source = SOURCES[0].read_text()
        self.assertIn(f'INTERFACE_VERSION = {mine_interface.INTERFACE_VERSION};', source)


class LeafTreeTests(unittest.TestCase):
    """Literal hashes: leaves hash(0x00 ‖ c), nodes hash(0x01 ‖ left ‖ right), padding with 32 zero bytes."""

    def test_three_commitments_are_padded_to_four_and_each_path_reaches_the_one_root(self):
        commitments = [bytes([n]) * 32 for n in (1, 2, 3)]
        leaves = [keccak(b'\x00' + c) for c in commitments] + [bytes(32)]
        root = keccak(b'\x01' + keccak(b'\x01' + leaves[0] + leaves[1]) + keccak(b'\x01' + leaves[2] + leaves[3]))
        self.assertEqual(mine_interface.leaf_path(commitments, 2), [bytes(32), keccak(b'\x01' + leaves[0] + leaves[1])])
        for position, commitment in enumerate(commitments):
            with self.subTest(position=position):
                path = mine_interface.leaf_path(commitments, position)
                self.assertEqual(mine_interface.root_of(commitment, position, path), root)

    def test_one_commitment_is_its_own_root_with_no_path(self):
        commitment = b'\x07' * 32
        self.assertEqual(mine_interface.leaf_path([commitment], 0), [])
        self.assertEqual(mine_interface.root_of(commitment, 0, []), keccak(b'\x00' + commitment))


if __name__ == '__main__':
    unittest.main()
